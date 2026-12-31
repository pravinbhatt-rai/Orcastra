# Database Design

## Current state

At the initial Phase 0 audit, no database configuration, schema, migration, or persistence code was found. PostgreSQL is the target transactional database.

Phase 1 adds a PostgreSQL 17 local Compose service, environment URL configuration, and a first migration ledger (`qe_schema_migrations`). The service began connecting to PostgreSQL in Phase 5. The Compose container became healthy under Colima, and the migration was applied using psql inside the container. A catalog query confirmed the ledger table.

## Ownership direction

When business persistence is introduced, order-manager owns durable order/client-idempotency state and portfolio-engine owns position/ledger state. Use transactions for state changes that must commit atomically. Preserve venue IDs and source event IDs for reconciliation. Apply fills idempotently using a unique venue + fill ID constraint. Dashboard caches are not authoritative.

## Undecided

Table layout, partitioning, retention, event-log design, migrations, and analytical storage require concrete phase requirements. No schema should be inferred from this note alone.

## Phase 5 order management

Migration 0002 creates oms_orders for current snapshots and original requests, oms_order_events for immutable versioned history, oms_receipts for idempotency, and oms_fills for venue/instrument fill uniqueness. The OMS writes all effects in one transaction under an order row lock. Recovery replays history into snapshots. See [Order management](ORDER_MANAGEMENT.md).

## Startup behavior

OMS migrations and replay finish before the service binds its listener. A failed migration rolls back its transaction. Recovery failure prevents startup. Nonterminal orders are counted for operational follow-up.

## Reconciliation history

Reconciliation issues and their resolution are recorded as OMS events and reflected in the order snapshot. PostgreSQL coordination locks prevent simultaneous reconciliation of the same order. No new tables are required.
