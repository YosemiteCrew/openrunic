# Loading a code system

openrunic ships terminology loaders and never terminology content. The clinically
useful code systems are licensed: some need a paid licence, some a national
affiliate agreement, and the terms differ per country and per deployment. A
project that bundled them would be redistributing content it has no right to
redistribute, and would be making a licensing decision on behalf of every
practice that installs it.

So the file comes from you, and this is how it gets in.

## What you need

1. **The content**, exported as `ndjson` or `tsv`, from whoever licenses it to
   you.
2. **A manifest** beside it, describing what the file is and asserting that this
   deployment may use it.

## The manifest

```json
{
  "systemUri": "http://loinc.org",
  "systemVersion": "2.83",
  "sourceName": "Regenstrief Institute, LOINC Complete (LoincTableCore)",
  "sourceReleaseDate": "2026-08-19",
  "contentHash": "sha256:<the payload's sha256>",
  "rowCount": 112405,
  "attestation": {
    "attestedBy": "A Person",
    "attestedRole": "Maintainer",
    "attestedAt": "2026-08-30T12:00:00+00:00",
    "licenceHeld": true,
    "licenceStatement": "This deployment holds a LOINC account with Regenstrief Institute and accepts the LOINC License for use of LOINC 2.83.",
    "licenceReference": "https://loinc.org/license/"
  }
}
```

Every field answers a question somebody asks later. `systemUri` and
`systemVersion` because a code means nothing without both, and a second release
has to stand beside the first rather than collide with it. `contentHash` because
a load is verifiable and repeatable or it is a mystery table. `rowCount` because
a truncated download otherwise reads as a smaller code system rather than as an
error.

`attestation` is the one part that is never optional. It records **who** said
this deployment holds a licence, **when** they said it, and **in their own
words** what they are asserting, so the answer to "who decided we could load
this" is a record instead of an argument. `licenceHeld` must be exactly `true`:
there is no default, no absent field that means consent, and nothing for a
template to fill in silently.

## Verifying before you load

```bash
cargo ops terminology verify \
  --manifest ./manifest.json \
  --content ./codes.ndjson \
  --format ndjson
```

It reports the system, the release, the row count, the verified hash and the
attestation, and exits non-zero when it refuses. These are the words it says then:

| Refusal                                                         | What it means                                         |
| --------------------------------------------------------------- | ----------------------------------------------------- |
| the manifest carries no complete licence attestation            | The manifest was filled in but not signed             |
| the manifest is not usable                                      | A field is missing or malformed                       |
| the payload hashes to one value, the manifest expects another   | The payload is not the file the manifest describes    |
| the manifest promises a number of rows, the payload has another | The download is truncated                             |
| some rows could not be read                                     | They are unusable, each reported with its line number |
| the file is not UTF-8 text                                      | It was exported in another encoding                   |
| the file contains no rows                                       | The payload carried no rows                           |

Nothing is loaded by this command. Pass `--emit <path>` for the normalised
rows, which carry the manifest's system and version on every row, with
duplicates already refused and defaults applied.

## Getting the rows in

`--emit rows.ndjson` writes one code to a line, in the form the API takes. There
are two ways from there.

**A small system goes through the API**, one code for each request. Whoever sends
them has to be an administrator of the practice, and `TOKEN` is their token:

```bash
while IFS= read -r row; do
  answer=$(curl --silent --show-error --write-out ' %{http_code}' \
    -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
    --data-binary "$row" http://localhost:4000/bff/v0/terminology)
  case $answer in
    *' 201' | *'already loaded'*' 409') ;;
    *) printf '%s\n' "$row" "$answer"; break ;;
  esac
done < rows.ndjson
```

It says nothing while all goes well. At a code that is not taken it stops, and
shows that code and the answer. When that is put right, with a new token for
example, start it again: it passes over what is loaded already, and leaves that
as it is. The API takes up to 255 characters for the system, 64 for a code and for
its parent, 256 for a display and 32 for the version.

**A large system goes into the table**, all of it or nothing. This says which
practices there are:

```bash
docker compose exec -T postgres psql -U openrunic -d openrunic \
  -c 'SELECT id, name FROM "Organisation"'
```

Save this as `load.sql`, with the id of yours in it:

```sql
BEGIN;
SET LOCAL timezone = 'UTC';
SELECT set_config('openrunic.tenant_id', '<id of the practice>', true);
CREATE TEMPORARY TABLE loaded (line jsonb) ON COMMIT DROP;
-- Two characters that JSON never has, so that every line is taken as it is.
COPY loaded FROM STDIN WITH (FORMAT csv, DELIMITER E'\x02', QUOTE E'\x01');
-- An id begins with the moment. It says which version of a code was loaded first.
INSERT INTO "TerminologyCode" ("id", "tenantId", "system", "code", "display",
    "version", "parentCode", "isActive", "properties", "updatedAt")
  SELECT (lpad(to_hex((extract(epoch FROM now()) * 1000)::bigint), 12, '0')
      || '7' || substr(gen_random_uuid()::text, 16))::uuid,
    current_setting('openrunic.tenant_id')::uuid,
    line->>'system', line->>'code', line->>'display', line->>'version',
    line->>'parentCode', (line->>'isActive')::boolean, line->'properties', now()
  FROM loaded;
COMMIT;
```

And run it with the rows:

```bash
docker compose exec -T postgres psql -U openrunic -d openrunic \
  -v ON_ERROR_STOP=1 -c "$(cat load.sql)" < rows.ndjson
```

It ends with `INSERT 0`, the number of rows and `COMMIT`. When a code of this
version is loaded already, it names that one and loads nothing. The audit trail
says who loaded a code through the API. It has nothing about codes that came in
this way, so keep the manifest.

Several versions of a code can be loaded, whichever way they came in. Looking one
up answers with the version that was loaded first.

## Converting a vendor export

Publishers ship what they ship. LOINC's `LoincTableCore.csv`, for example, is
CSV with its own column names, and the loader takes `ndjson` or `tsv` with a
fixed column order. Converting is your step, and it is deliberately not this
tool's: a converter per publisher would put vendor-specific mapping decisions
into a package whose entire point is that it makes none.

Compute the hash **after** converting, over the file you are actually loading:

```bash
shasum -a 256 codes.ndjson
```
