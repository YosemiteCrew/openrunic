-- Brings old rows to where the ones of today are.
--
-- Orders: until now nothing told an order that its result had come. It stayed open for good, and whoever
-- ordered the same again was held up. From this release on a report moves the order that it answers, and
-- here the same is done for the reports that are there.
--
-- The rest is what four earlier migrations left out. Each of them changed rows that were there already, for
-- all practices at once. That works for an owner who is a superuser, as in docker-compose.yml. The owner of
-- a managed Postgres is held to the policies like everybody else, so there they saw no row and reported
-- success. Whoever upgraded such a database from 0.1.0 or 0.2.0 has these gaps: what was handed out for a
-- prescription before counts for nothing, and a patient does not find the messages from before.
--
-- And one form of the demo practice had a question of a kind that no form can have, so nobody could read the answers
-- to it. It is put right as well.
--
-- Where nothing is missing, this changes nothing.

DO $$
DECLARE
  practices UUID[];
  practice UUID;
  -- Until then nobody counted notices, and every statement said one.
  counted CONSTANT TIMESTAMP := (
    SELECT max("finished_at") AT TIME ZONE 'UTC'
    FROM "_prisma_migrations"
    WHERE "migration_name" = '20260821000000_collections_workflow' AND "rolled_back_at" IS NULL
  );
BEGIN
  -- Only the list of practices is needed without saying which one is meant. All the rest is done for one
  -- practice after the other, with the policies in force.
  --
  -- Every row that anybody adds looks at that list, and nobody gets at it while its policy is off. So this is
  -- undone as soon as the list is read. The earlier release goes on working while the rest is done.
  BEGIN
    ALTER TABLE "Organisation" NO FORCE ROW LEVEL SECURITY;
    SELECT array_agg("id") INTO practices FROM "Organisation";
    RAISE EXCEPTION USING ERRCODE = 'OR001';
  EXCEPTION WHEN SQLSTATE 'OR001' THEN
    NULL;
  END;

  FOREACH practice IN ARRAY coalesce(practices, '{}') LOOP
    PERFORM set_config('openrunic.tenant_id', practice::TEXT, true);

    -- The same as `follow` in crates/api-orders/src/orders.rs does for a report of today.
    UPDATE "ServiceRequest" AS asked
    SET "status" = answer."status", "updatedAt" = now() AT TIME ZONE 'UTC'
    FROM (
      SELECT
        "serviceRequestId", "patientId",
        CASE
          WHEN bool_or("status" IN ('FINAL', 'AMENDED', 'CORRECTED', 'APPENDED')) THEN 'RESULTED'
          ELSE 'IN_PROGRESS'
        END::"ServiceRequestStatus" AS "status"
      FROM "DiagnosticReport"
      WHERE "tenantId" = practice AND "status" NOT IN ('CANCELLED', 'ENTERED_IN_ERROR')
      GROUP BY "serviceRequestId", "patientId"
    ) AS answer
    WHERE asked."id" = answer."serviceRequestId"
      AND asked."tenantId" = practice
      AND asked."patientId" = answer."patientId"
      AND asked."status" IN ('SIGNED', 'TRANSMITTED', 'IN_PROGRESS')
      AND asked."status" <> answer."status";

    -- As in 20260918000000_message_patient_compartment: a message belongs to the patient of its thread.
    UPDATE "Message" AS message
    SET "patientId" = thread."patientId"
    FROM "MessageThread" AS thread
    WHERE thread."id" = message."threadId"
      AND thread."tenantId" = practice
      AND thread."patientId" IS NOT NULL
      AND message."patientId" IS NULL;

    -- As in 20260912120000_prescription_fills, which says why it asks for all of this.
    INSERT INTO "PrescriptionFill" (
      "id", "tenantId", "patientId", "prescriptionId", "stockPostingId", "filledOn", "createdAt", "updatedAt"
    )
    SELECT
      gen_random_uuid(), practice, posting."patientId", posting."prescriptionId", posting."id",
      posting."occurredOn", posting."createdAt", posting."updatedAt"
    FROM "StockPosting" AS posting
    JOIN "MedicationRequest" AS prescription
      ON prescription."id" = posting."prescriptionId"
      AND prescription."tenantId" = posting."tenantId"
      AND prescription."patientId" = posting."patientId"
    WHERE posting."tenantId" = practice
      AND posting."kind" = 'DISPENSE'
      AND EXISTS (
        SELECT FROM "StockMovement" AS movement
        WHERE movement."postingId" = posting."id"
          AND movement."tenantId" = practice
          AND movement."kind" = 'DISPENSE'
          AND movement."quantity" > 0
      )
    ON CONFLICT ("stockPostingId") DO NOTHING;

    -- As in 20260823120000_lot_status_history: a lot has been in the state it is in since it came. One that
    -- has been released since then was in another before that. Which one nobody wrote down, so it was
    -- quarantined: a question about those days should rather refuse a lot than hand it out.
    INSERT INTO "StockLotStatusChange" (
      "id", "tenantId", "lotId", "status", "effectiveOn", "lotSeq", "reason", "createdAt", "updatedAt"
    )
    SELECT
      gen_random_uuid(), practice, lot."id",
      CASE WHEN first."status" IS NULL THEN lot."status" ELSE 'QUARANTINED' END,
      lot."receivedOn", 0,
      'Filled in afterwards. The state it was in before the next entry was not recorded.',
      now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC'
    FROM "StockLot" AS lot
    LEFT JOIN LATERAL (
      SELECT change."status", change."effectiveOn"
      FROM "StockLotStatusChange" AS change
      WHERE change."tenantId" = practice AND change."lotId" = lot."id"
      ORDER BY change."effectiveOn", change."lotSeq"
      LIMIT 1
    ) AS first ON true
    WHERE lot."tenantId" = practice
      AND (
        first."status" IS NULL
        OR (first."status" = 'AVAILABLE' AND first."effectiveOn" > lot."receivedOn")
      );

    -- As in 20260821000000_collections_workflow: to send a statement was the first notice, and one that
    -- nobody had sent yet has had none.
    UPDATE "Statement" SET "lastNoticeAt" = "deliveredAt"
    WHERE "tenantId" = practice AND "lastNoticeAt" IS NULL AND "deliveredAt" < counted;

    UPDATE "Statement" SET "dunningCycle" = 0
    WHERE "tenantId" = practice
      AND "createdAt" < counted
      AND "dunningCycle" = 1
      AND "lastNoticeAt" IS NULL
      AND ("status" IN ('DRAFT', 'GENERATED') OR "deliveredAt" >= counted);

    -- The form is now as the demo practice of today has it, and the answers stay as they are.
    UPDATE "FormDefinition"
    SET "updatedAt" = now() AT TIME ZONE 'UTC', "definition" = '{"fields": [
        {"key": "painScore", "type": "number", "label": "Pain today (0-10)", "min": 0, "max": 10, "promote": {"graphable": true}},
        {"key": "smokingStatus", "type": "codedValue", "label": "Tobacco use", "system": "http://snomed.info/sct", "options": [
          {"value": "266919005", "label": "Never smoked tobacco"},
          {"value": "77176002", "label": "Current smoker"},
          {"value": "8517006", "label": "Former smoker"}
        ], "promote": {"searchable": true}},
        {"key": "exerciseMinutesPerWeek", "type": "number", "label": "Minutes of exercise per week", "promote": {"graphable": true}}
      ]}'
    WHERE "tenantId" = practice AND "definition" = '{"fields": [
        {"key": "painScore", "type": "number", "label": "Pain today (0-10)", "min": 0, "max": 10},
        {"key": "smokingStatus", "type": "code", "label": "Tobacco use", "valueSet": [
          {"code": "266919005", "display": "Never smoked tobacco"},
          {"code": "77176002", "display": "Current smoker"},
          {"code": "8517006", "display": "Former smoker"}
        ]},
        {"key": "exerciseMinutesPerWeek", "type": "number", "label": "Minutes of exercise per week"}
      ]}';
  END LOOP;

  PERFORM set_config('openrunic.tenant_id', '', true);
END
$$;
