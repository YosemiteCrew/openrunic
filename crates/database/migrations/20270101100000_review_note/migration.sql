-- What somebody has written about a report when they signed it off.
--
-- It was kept in the text of the report, so a correction by the laboratory took it away. What was signed before still has
-- it there: nothing on record says where the one ends and the other begins.
ALTER TABLE "DiagnosticReport" ADD COLUMN "reviewNote" TEXT;
