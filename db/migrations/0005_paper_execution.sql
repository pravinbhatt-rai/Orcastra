ALTER TABLE oms_orders
    ADD COLUMN execution_mode TEXT NOT NULL DEFAULT 'manual'
        CHECK (execution_mode IN ('manual', 'paper')),
    ADD COLUMN execution_run_id UUID,
    ADD CONSTRAINT oms_order_execution_run_check
        CHECK ((execution_mode = 'paper') = (execution_run_id IS NOT NULL));

CREATE INDEX oms_paper_recovery ON oms_orders(execution_run_id, order_id)
    WHERE execution_mode = 'paper';

CREATE TABLE qe_paper_runs (
    run_id UUID PRIMARY KEY,
    simulator_version INTEGER NOT NULL CHECK (simulator_version > 0),
    config JSONB NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('active', 'diverged')),
    divergence_reason TEXT,
    wall_start_ms BIGINT NOT NULL CHECK (wall_start_ms >= 0),
    virtual_time_ms BIGINT NOT NULL DEFAULT 0 CHECK (virtual_time_ms >= 0),
    next_operation_sequence BIGINT NOT NULL DEFAULT 1 CHECK (next_operation_sequence > 0),
    next_simulator_order_id BIGINT NOT NULL DEFAULT 1 CHECK (next_simulator_order_id > 0),
    next_owner_id BIGINT NOT NULL DEFAULT 1 CHECK (next_owner_id > 0),
    created_at_ms BIGINT NOT NULL CHECK (created_at_ms >= 0),
    CHECK ((status = 'diverged') = (divergence_reason IS NOT NULL))
);

CREATE UNIQUE INDEX qe_paper_single_active_run ON qe_paper_runs((TRUE))
    WHERE status IN ('active', 'diverged');

CREATE TABLE qe_paper_user_owners (
    run_id UUID NOT NULL REFERENCES qe_paper_runs(run_id),
    user_id UUID NOT NULL,
    owner_id BIGINT NOT NULL CHECK (owner_id > 0),
    PRIMARY KEY (run_id, user_id),
    UNIQUE (run_id, owner_id),
    UNIQUE (run_id, user_id, owner_id)
);

CREATE TABLE qe_paper_orders (
    run_id UUID NOT NULL,
    simulator_order_id BIGINT NOT NULL CHECK (simulator_order_id > 0),
    oms_order_id UUID NOT NULL REFERENCES oms_orders(order_id),
    user_id UUID NOT NULL,
    owner_id BIGINT NOT NULL CHECK (owner_id > 0),
    PRIMARY KEY (run_id, simulator_order_id),
    UNIQUE (run_id, oms_order_id),
    FOREIGN KEY (run_id, user_id, owner_id)
        REFERENCES qe_paper_user_owners(run_id, user_id, owner_id)
);

CREATE TABLE qe_paper_operations (
    run_id UUID NOT NULL REFERENCES qe_paper_runs(run_id),
    sequence BIGINT NOT NULL CHECK (sequence > 0),
    target_time_ms BIGINT NOT NULL CHECK (target_time_ms >= 0),
    idempotency_key TEXT,
    payload JSONB NOT NULL,
    completed BOOLEAN NOT NULL DEFAULT FALSE,
    completed_at_ms BIGINT,
    PRIMARY KEY (run_id, sequence),
    UNIQUE (run_id, idempotency_key),
    CHECK (completed = (completed_at_ms IS NOT NULL))
);

CREATE TABLE qe_paper_reports (
    run_id UUID NOT NULL,
    operation_sequence BIGINT NOT NULL,
    delivery_index BIGINT NOT NULL CHECK (delivery_index >= 0),
    payload JSONB NOT NULL,
    delivered BOOLEAN NOT NULL DEFAULT FALSE,
    delivered_at_ms BIGINT,
    PRIMARY KEY (run_id, operation_sequence, delivery_index),
    FOREIGN KEY (run_id, operation_sequence)
        REFERENCES qe_paper_operations(run_id, sequence),
    CHECK (delivered = (delivered_at_ms IS NOT NULL))
);

ALTER TABLE qe_paper_runs ENABLE ROW LEVEL SECURITY;
ALTER TABLE qe_paper_user_owners ENABLE ROW LEVEL SECURITY;
ALTER TABLE qe_paper_orders ENABLE ROW LEVEL SECURITY;
ALTER TABLE qe_paper_operations ENABLE ROW LEVEL SECURITY;
ALTER TABLE qe_paper_reports ENABLE ROW LEVEL SECURITY;

DO $$
DECLARE
    relation_name TEXT;
BEGIN
    FOREACH relation_name IN ARRAY ARRAY[
        'qe_paper_runs',
        'qe_paper_user_owners',
        'qe_paper_orders',
        'qe_paper_operations',
        'qe_paper_reports'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'anon') THEN
            EXECUTE format('REVOKE ALL ON TABLE %I FROM anon', relation_name);
        END IF;
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'authenticated') THEN
            EXECUTE format('REVOKE ALL ON TABLE %I FROM authenticated', relation_name);
        END IF;
    END LOOP;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'qe_service') THEN
        GRANT USAGE ON SCHEMA public TO qe_service;
        GRANT SELECT, INSERT, UPDATE ON qe_paper_runs TO qe_service;
        GRANT SELECT, INSERT ON qe_paper_user_owners TO qe_service;
        GRANT SELECT, INSERT ON qe_paper_orders TO qe_service;
        GRANT SELECT, INSERT, UPDATE ON qe_paper_operations TO qe_service;
        GRANT SELECT, INSERT, UPDATE ON qe_paper_reports TO qe_service;

        CREATE POLICY qe_service_runtime_access ON qe_paper_runs
            TO qe_service USING (true) WITH CHECK (true);
        CREATE POLICY qe_service_runtime_access ON qe_paper_user_owners
            TO qe_service USING (true) WITH CHECK (true);
        CREATE POLICY qe_service_runtime_access ON qe_paper_orders
            TO qe_service USING (true) WITH CHECK (true);
        CREATE POLICY qe_service_runtime_access ON qe_paper_operations
            TO qe_service USING (true) WITH CHECK (true);
        CREATE POLICY qe_service_runtime_access ON qe_paper_reports
            TO qe_service USING (true) WITH CHECK (true);
    END IF;
END
$$;
