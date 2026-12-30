-- Which part of a payment takes back which other one.
--
-- When a payment is voided or refunded, an opposite of each of its parts is written. A receipt says what the payment itself
-- was for, and amounts alone do not tell the two apart: a payment can also take something back for one service and be for
-- another. Release 0.5.0 wrote no such opposites, so there is none to fill in.
--
-- Expand-only: a program that does not know the column leaves it empty and goes on as before.
ALTER TABLE "PaymentAllocation" ADD COLUMN "reversesAllocationId" UUID;

-- A part is taken back once.
CREATE UNIQUE INDEX "PaymentAllocation_tenantId_reversesAllocationId_key"
  ON "PaymentAllocation" ("tenantId", "reversesAllocationId");

-- The one that takes it back is of the same payment and about the same patient, whichever program writes it.
CREATE UNIQUE INDEX "PaymentAllocation_tenantId_paymentId_patientId_id_key"
  ON "PaymentAllocation" ("tenantId", "paymentId", "patientId", "id");

ALTER TABLE "PaymentAllocation" ADD CONSTRAINT "PaymentAllocation_reversesAllocationId_fkey"
  FOREIGN KEY ("tenantId", "paymentId", "patientId", "reversesAllocationId")
  REFERENCES "PaymentAllocation" ("tenantId", "paymentId", "patientId", "id") ON DELETE RESTRICT ON UPDATE CASCADE;
