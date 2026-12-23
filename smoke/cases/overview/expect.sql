SELECT version, count(*), sum(ok) FROM _skill_runs GROUP BY version;
