SELECT json_array_length(walnut_requests());
SELECT * FROM stopped;
SELECT kind, count(*) FROM _log WHERE kind IN ('error','end') GROUP BY kind;
SELECT count(*) FROM _wakeups;
