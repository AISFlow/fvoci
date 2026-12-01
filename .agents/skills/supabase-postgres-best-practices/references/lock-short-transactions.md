---
title: Keep Transactions Short to Reduce Lock Contention
impact: MEDIUM-HIGH
impactDescription: 3-5x throughput improvement, fewer deadlocks
tags: transactions, locking, contention, performance
---

## Keep Transactions Short to Reduce Lock Contention

Long-running transactions hold locks that block other queries. Keep transactions as short as possible.

**Incorrect (long transaction with external calls):**

```sql
begin;
select * from orders where id = 1 for update;  -- Lock acquired

-- Application makes HTTP call to payment API (2-5 seconds)
-- Other queries on this row are blocked!

update orders set status = 'paid' where id = 1;
commit;  -- Lock held for entire duration
```

**Correct (minimal transaction scope):**

```sql
-- 1. Claim the order in a short transaction: only the request whose UPDATE
--    returns a row goes on to charge
update orders
set status = 'charging', charging_since = now()
where id = $1 and status = 'pending'
returning id;

-- 2. Call the API outside any transaction, with an idempotency key of the order,
--    so that a retry charges once
-- Application: response = await paymentAPI.charge({ idempotencyKey: `order-${id}`, ... })

-- 3. Record the result in another short transaction
update orders
set status = 'paid', payment_id = $1
where id = $2 and status = 'charging'
returning *;  -- lock held for milliseconds
```

If the process dies between 2 and 3, the order stays `charging`: a reconciliation job looks up the orders `charging` for longer than a charge takes, asks the payment API by the same idempotency key, and records `paid` or puts them back to `pending`.

Use `statement_timeout` to prevent runaway transactions:

```sql
-- For the rest of the session: abort statements running longer than 30 seconds
set statement_timeout = '30s';

-- For one transaction only: SET LOCAL, after BEGIN (it ends with the transaction)
begin;
set local statement_timeout = '5s';
-- ...
commit;
```

Reference: [Transaction Management](https://www.postgresql.org/docs/current/tutorial-transactions.html)
