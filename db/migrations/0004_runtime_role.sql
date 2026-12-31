DO $$
DECLARE
    relation_name TEXT;
BEGIN
    FOREACH relation_name IN ARRAY ARRAY[
        'oms_orders',
        'oms_order_events',
        'oms_receipts',
        'oms_fills'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'anon') THEN
            EXECUTE format('REVOKE ALL ON TABLE %I FROM anon', relation_name);
        END IF;
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'authenticated') THEN
            EXECUTE format('REVOKE ALL ON TABLE %I FROM authenticated', relation_name);
        END IF;
    END LOOP;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'qe_service') THEN
        REVOKE CREATE ON SCHEMA public FROM qe_service;
        GRANT USAGE ON SCHEMA public TO qe_service;
        GRANT SELECT, INSERT, UPDATE ON oms_orders TO qe_service;
        GRANT SELECT, INSERT ON oms_order_events TO qe_service;
        GRANT SELECT, INSERT ON oms_receipts TO qe_service;
        GRANT SELECT, INSERT ON oms_fills TO qe_service;

        CREATE POLICY qe_service_runtime_access ON oms_orders
            TO qe_service USING (true) WITH CHECK (true);
        CREATE POLICY qe_service_runtime_access ON oms_order_events
            TO qe_service USING (true) WITH CHECK (true);
        CREATE POLICY qe_service_runtime_access ON oms_receipts
            TO qe_service USING (true) WITH CHECK (true);
        CREATE POLICY qe_service_runtime_access ON oms_fills
            TO qe_service USING (true) WITH CHECK (true);
    END IF;
END
$$;
