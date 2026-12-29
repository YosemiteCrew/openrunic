-- Whether a payment lowered the balances of the statements when it was posted.
--
-- Whoever takes a payment back raises the balances again. That is right only for those that the payment had
-- lowered, and until now nothing said which these were. No earlier release lowered any, so none of the
-- payments that are there did.
ALTER TABLE "Payment" ADD COLUMN "settles" BOOLEAN NOT NULL DEFAULT false;
