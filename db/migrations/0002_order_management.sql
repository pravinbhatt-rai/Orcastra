CREATE TABLE oms_orders (
    order_id UUID PRIMARY KEY,
    client_order_id TEXT NOT NULL UNIQUE,
    venue TEXT NOT NULL,
    exchange_order_id TEXT,
    original_request JSONB NOT NULL,
    version BIGINT NOT NULL CHECK (version > 0),
    state JSONB NOT NULL,
    UNIQUE (venue, exchange_order_id)
);

CREATE TABLE oms_order_events (
    order_id UUID NOT NULL REFERENCES oms_orders(order_id),
    version BIGINT NOT NULL CHECK (version > 0),
    event_id UUID NOT NULL UNIQUE,
    occurred_at_ms BIGINT NOT NULL,
    payload JSONB NOT NULL,
    fill_id TEXT,
    PRIMARY KEY (order_id, version)
);
CREATE UNIQUE INDEX oms_unique_fill ON oms_order_events(order_id, fill_id) WHERE fill_id IS NOT NULL;

CREATE TABLE oms_receipts (
    order_id UUID NOT NULL REFERENCES oms_orders(order_id),
    receipt_key TEXT NOT NULL,
    payload JSONB NOT NULL,
    PRIMARY KEY (order_id, receipt_key)
);

CREATE FUNCTION oms_immutable_event() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'order event history is immutable';
END;
$$;
CREATE TRIGGER oms_events_append_only BEFORE UPDATE OR DELETE ON oms_order_events
FOR EACH ROW EXECUTE FUNCTION oms_immutable_event();

-- Fill identity is scoped to venue and instrument, including across orders.
CREATE TABLE oms_fills (
    venue TEXT NOT NULL,
    instrument TEXT NOT NULL,
    fill_id TEXT NOT NULL,
    order_id UUID NOT NULL REFERENCES oms_orders(order_id),
    PRIMARY KEY (venue, instrument, fill_id)
);
