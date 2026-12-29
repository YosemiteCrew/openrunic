-- What a statement asked for when somebody said what its balance is.
--
-- A payment is taken off that. Until now nothing said what a balance was made of, so a charge that came in later could not
-- be told from one that the patient had been asked for. Statements that are there already do not say it either. For
-- them it is worked out when the first payment settles them.
ALTER TABLE "Statement" ADD COLUMN "asked" JSONB;
