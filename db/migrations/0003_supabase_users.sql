ALTER TABLE oms_orders ADD COLUMN owner_id UUID;

ALTER TABLE oms_orders
    DROP CONSTRAINT oms_orders_client_order_id_key;

CREATE UNIQUE INDEX oms_orders_owner_client_order_id
    ON oms_orders(owner_id, client_order_id)
    WHERE owner_id IS NOT NULL;

CREATE UNIQUE INDEX oms_orders_legacy_client_order_id
    ON oms_orders(client_order_id)
    WHERE owner_id IS NULL;

-- All application data is accessed through the authenticated Rust API.
-- Supabase's direct Data API must not bypass OMS invariants or ownership checks.
ALTER TABLE oms_orders ENABLE ROW LEVEL SECURITY;
ALTER TABLE oms_order_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE oms_receipts ENABLE ROW LEVEL SECURITY;
ALTER TABLE oms_fills ENABLE ROW LEVEL SECURITY;
