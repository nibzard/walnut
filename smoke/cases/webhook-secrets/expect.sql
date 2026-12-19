SELECT id, kind, key, status, attempts, error, claim IS NULL, claimed_until IS NULL FROM outbox ORDER BY id;
SELECT v.key, v.value->>'$[0]', v.value->>'$[1]', v.value->>'$[3]', h.key, h.value FROM json_each(walnut_routes()) v, json_each(v.value, '$[4]') h
WHERE h.key NOT IN ('host') ORDER BY v.key, h.key;
SELECT name, value, hosts FROM _secrets;
