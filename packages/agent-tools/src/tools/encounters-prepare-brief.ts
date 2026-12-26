import { z } from 'zod';

import { ToolError } from '../errors.js';
import { defineTool, type ToolContext } from '../registry.js';

import { assertChartBound } from './patient-shared.js';
import { apiListSchema, recordCardSchema, type RecordCard } from './shared.js';

/**
 * Prepares a source-linked encounter brief for a clinician.
 *
 * The brief summarises the patient's existing records that are relevant to the
 * upcoming encounter, with every point linked to its source so the clinician
 * can verify it directly. It reads and only reads - no clinical judgment is
 * applied here; the model chooses which encounter to prepare for and nothing
 * else.
 *
 * The tool fetches the encounter, then reads the patient's active problems,
 * current medications, active allergies, recent immunisations, and recent
 * observations. Each section lists its records as cards, and every card cites
 * the row and field it was read from so the clinician can verify each point.
 */

const BRIEF_SECTIONS = [
  'active-problems',
  'current-medications',
  'active-allergies',
  'recent-immunisations',
  'recent-observations',
  'recent-encounters',
] as const;

const SECTION_STATES = ['present', 'empty'] as const;

const encounterSchema = z.object({
  id: z.string(),
  patientId: z.string(),
  providerId: z.string(),
  status: z.string(),
  class: z.string(),
  reasonCode: z.string().nullable(),
  reasonText: z.string().nullable(),
  startedAt: z.string(),
  endedAt: z.string().nullable(),
  updatedAt: z.string(),
});

type Encounter = z.infer<typeof encounterSchema>;

const problemSchema = z.object({
  id: z.string(),
  patientId: z.string(),
  category: z.string(),
  code: z.string(),
  codeSystem: z.string(),
  display: z.string(),
  snomedCode: z.string().nullable(),
  clinicalStatus: z.string(),
  verificationStatus: z.string(),
  onsetDate: z.string().nullable(),
  abatementDate: z.string().nullable(),
  updatedAt: z.string(),
});

type Problem = z.infer<typeof problemSchema>;

const medicationStatementSchema = z.object({
  id: z.string(),
  patientId: z.string(),
  rxnormCode: z.string().nullable(),
  display: z.string(),
  sigText: z.string().nullable(),
  status: z.string(),
  source: z.string(),
  effectiveStart: z.string().nullable(),
  effectiveEnd: z.string().nullable(),
  updatedAt: z.string(),
});

type MedicationStatement = z.infer<typeof medicationStatementSchema>;

const allergySchema = z.object({
  id: z.string(),
  patientId: z.string(),
  type: z.string(),
  category: z.string(),
  criticality: z.string(),
  clinicalStatus: z.string(),
  substanceCode: z.string().nullable(),
  substanceCodeSystem: z.string().nullable(),
  substanceDisplay: z.string(),
  reactionCodes: z.array(z.string()),
  reactionText: z.string().nullable(),
  severity: z.string().nullable(),
  onsetDate: z.string().nullable(),
  updatedAt: z.string(),
});

type Allergy = z.infer<typeof allergySchema>;

const immunisationSchema = z.object({
  id: z.string(),
  patientId: z.string(),
  status: z.string(),
  cvxCode: z.string(),
  display: z.string(),
  lotNumber: z.string().nullable(),
  administeredAt: z.string(),
  updatedAt: z.string(),
});

type Immunisation = z.infer<typeof immunisationSchema>;

const observationSchema = z.object({
  id: z.string(),
  patientId: z.string(),
  category: z.string(),
  status: z.string(),
  loincCode: z.string().nullable(),
  code: z.string(),
  codeSystem: z.string(),
  display: z.string(),
  valueNumber: z.number().nullable(),
  valueText: z.string().nullable(),
  valueCode: z.string().nullable(),
  unit: z.string().nullable(),
  referenceLow: z.number().nullable(),
  referenceHigh: z.number().nullable(),
  interpretationCode: z.string().nullable(),
  effectiveAt: z.string(),
  updatedAt: z.string(),
});

type Observation = z.infer<typeof observationSchema>;

const recentEncounterSchema = z.object({
  id: z.string(),
  patientId: z.string(),
  status: z.string(),
  class: z.string(),
  reasonCode: z.string().nullable(),
  reasonText: z.string().nullable(),
  startedAt: z.string(),
  endedAt: z.string().nullable(),
  updatedAt: z.string(),
});

type RecentEncounter = z.infer<typeof recentEncounterSchema>;

const sectionItemSchema = z.strictObject({
  section: z.enum(BRIEF_SECTIONS),
  state: z.enum(SECTION_STATES),
  count: z.int().min(0),
  /** Human-readable reason when state is 'empty'. */
  reason: z.string().max(256).nullable(),
  /** One card per record, each citing the row and field it was read from. */
  items: z.array(recordCardSchema).max(50),
});

type SectionItem = z.infer<typeof sectionItemSchema>;
type Section = (typeof BRIEF_SECTIONS)[number];

const outputSchema = z.strictObject({
  queryRan: z.string().max(512),
  encounterId: z.string(),
  patientId: z.string(),
  /** The encounter's `updatedAt`, the same on a read before the sections were
   *  checked and on a read after. An encounter that changed in between is not
   *  described: the tool fails and asks for a fresh read rather than answer
   *  from two versions. */
  sourceVersion: z.string(),
  encounterStatus: z.string().max(32),
  encounterClass: z.string().max(32),
  encounterReason: z.string().max(256).nullable(),
  startedAt: z.string(),
  sections: z.array(sectionItemSchema).length(BRIEF_SECTIONS.length),
});

export type EncounterBrief = z.infer<typeof outputSchema>;

export const encountersPrepareBrief = defineTool({
  id: 'encounters.prepareBrief',
  tier: 'READ',
  trustClass: 'reader',
  approval: 'never',
  requiredScopes: ['encounter.read'],
  surfaces: ['staff'],
  summary:
    "Prepares a source-linked brief of the patient's existing records for an upcoming encounter.",
  activityLabel: 'Preparing the encounter brief',
  maxResultRows: 1,
  compartmentBound: true,
  input: z.strictObject({ encounterId: z.uuid() }),
  output: outputSchema,

  async execute(input, context) {
    assertChartBound(context, 'encounters.prepareBrief');

    const encounter = await readEncounter(input.encounterId, context);

    const patientId = encounter.patientId;
    const [problems, medications, allergies, immunisations, observations, recentEncounters] =
      await Promise.all([
        readList(context, patientId, 'problems', problemSchema, {
          path: '/bff/v0/problems',
          query: { clinicalStatus: 'ACTIVE', pageSize: 50, sort: 'recordedAt', order: 'desc' },
        }),
        readList(context, patientId, 'medications', medicationStatementSchema, {
          path: '/bff/v0/medications/statements',
          query: { status: 'ACTIVE', pageSize: 50, sort: 'reportedAt', order: 'desc' },
        }),
        readList(context, patientId, 'allergies', allergySchema, {
          path: '/bff/v0/allergies',
          query: { clinicalStatus: 'ACTIVE', pageSize: 50, sort: 'recordedAt', order: 'desc' },
        }),
        readList(context, patientId, 'immunisations', immunisationSchema, {
          path: '/bff/v0/immunisations',
          query: { pageSize: 20, sort: 'administeredAt', order: 'desc' },
        }),
        readList(context, patientId, 'observations', observationSchema, {
          path: '/bff/v0/observations',
          query: { pageSize: 20, sort: 'effectiveAt', order: 'desc' },
        }),
        readList(context, patientId, 'encounters', recentEncounterSchema, {
          path: '/bff/v0/encounters',
          query: { pageSize: 10, sort: 'startedAt', order: 'desc' },
        }),
      ]);

    const current = await readEncounter(input.encounterId, context);
    if (current.updatedAt !== encounter.updatedAt) {
      throw new ToolError(
        'AGENT_TOOL_FAILED',
        'The encounter changed while it was being read. Ask again for its current state.',
        { toolId: 'encounters.prepareBrief' }
      );
    }

    return buildBrief(encounter, {
      problems,
      medications,
      allergies,
      immunisations,
      observations,
      recentEncounters: recentEncounters.filter((e) => e.id !== input.encounterId),
    });
  },
});

async function readEncounter(encounterId: string, context: ToolContext): Promise<Encounter> {
  return encounterSchema.parse(
    await context.api.call({ method: 'GET', path: `/bff/v0/encounters/${encounterId}` }, context)
  );
}

/**
 * Reads one of the patient's lists. Every row must belong to the encounter's
 * patient: a row from another chart aborts the turn rather than being shown.
 */
async function readList<T extends z.ZodType<{ patientId: string }>>(
  context: ToolContext,
  patientId: string,
  noun: string,
  item: T,
  request: { path: string; query: Record<string, string | number> }
): Promise<z.infer<T>[]> {
  const body = await context.api.call(
    { method: 'GET', path: request.path, query: { patientId, ...request.query } },
    context
  );
  const parsed = apiListSchema(item).safeParse(body);
  if (!parsed.success) {
    throw new ToolError(
      'AGENT_TOOL_OUTPUT_INVALID',
      `encounters.prepareBrief read ${noun} the API described differently than expected.`,
      { toolId: 'encounters.prepareBrief' }
    );
  }
  const rows = parsed.data.data as z.infer<T>[];
  if (rows.some((row) => row.patientId !== patientId)) {
    throw new ToolError(
      'AGENT_COMPARTMENT_VIOLATION',
      `encounters.prepareBrief read ${noun} outside the encounter's chart. The turn was aborted.`,
      { toolId: 'encounters.prepareBrief' }
    );
  }
  return rows;
}

function buildBrief(
  encounter: Encounter,
  data: {
    problems: Problem[];
    medications: MedicationStatement[];
    allergies: Allergy[];
    immunisations: Immunisation[];
    observations: Observation[];
    recentEncounters: RecentEncounter[];
  }
): EncounterBrief {
  const sections: SectionItem[] = [
    buildSection('active-problems', data.problems.map(problemCard)),
    buildSection('current-medications', data.medications.map(medicationCard)),
    buildSection('active-allergies', data.allergies.map(allergyCard)),
    buildSection('recent-immunisations', data.immunisations.map(immunisationCard)),
    buildSection('recent-observations', data.observations.map(observationCard)),
    buildSection('recent-encounters', data.recentEncounters.map(encounterCard)),
  ];

  return {
    queryRan: `encounter brief for ${encounter.id}`,
    encounterId: encounter.id,
    patientId: encounter.patientId,
    sourceVersion: encounter.updatedAt,
    encounterStatus: encounter.status,
    encounterClass: encounter.class,
    encounterReason: encounter.reasonText ?? encounter.reasonCode ?? null,
    startedAt: encounter.startedAt,
    sections,
  };
}

function buildSection(section: Section, items: RecordCard[]): SectionItem {
  if (items.length === 0) {
    return {
      section,
      state: 'empty',
      count: 0,
      reason: `No ${section.replace('-', ' ')} recorded.`,
      items,
    };
  }
  return { section, state: 'present', count: items.length, reason: null, items };
}

/** A card whose label is the stored value at `field`, so the source names what is shown. */
function card(
  type: string,
  row: { id: string },
  field: string,
  label: string,
  fields: Record<string, string | number | null>
): RecordCard {
  return {
    type,
    id: row.id,
    label: label.slice(0, 256),
    fields: Object.entries(fields)
      .filter((entry): entry is [string, string | number] => entry[1] !== null)
      .map(([name, value]) => ({ name, value: String(value).slice(0, 512) })),
    source: { resourceType: type, resourceId: row.id, field },
  };
}

function problemCard(p: Problem): RecordCard {
  return card('Problem', p, 'display', p.display, {
    code: `${p.codeSystem} ${p.code}`,
    verificationStatus: p.verificationStatus,
    onsetDate: p.onsetDate,
  });
}

function medicationCard(m: MedicationStatement): RecordCard {
  return card('MedicationStatement', m, 'display', m.display, {
    sigText: m.sigText,
    source: m.source,
    effectiveStart: m.effectiveStart,
  });
}

function allergyCard(a: Allergy): RecordCard {
  return card('Allergy', a, 'substanceDisplay', a.substanceDisplay, {
    criticality: a.criticality,
    severity: a.severity,
    reactionText: a.reactionText,
  });
}

function immunisationCard(i: Immunisation): RecordCard {
  return card('Immunisation', i, 'display', i.display, {
    status: i.status,
    administeredAt: i.administeredAt,
  });
}

function observationCard(o: Observation): RecordCard {
  const value = o.valueNumber === null ? (o.valueText ?? o.valueCode) : String(o.valueNumber);
  return card('Observation', o, 'display', o.display, {
    value: value !== null && o.unit !== null ? `${value} ${o.unit}` : value,
    interpretationCode: o.interpretationCode,
    effectiveAt: o.effectiveAt,
  });
}

function encounterCard(e: RecentEncounter): RecordCard {
  const [field, label] = encounterLabel(e);
  return card('Encounter', e, field, label, {
    status: e.status,
    class: e.class,
    startedAt: e.startedAt,
  });
}

function encounterLabel(e: RecentEncounter): [string, string] {
  if (e.reasonText !== null) return ['reasonText', e.reasonText];
  if (e.reasonCode !== null) return ['reasonCode', e.reasonCode];
  return ['class', e.class];
}
