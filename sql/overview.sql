WITH recent AS (
    SELECT skill, version, max(rowid) AS last_run,
           count(*) AS runs, count(*) FILTER (WHERE ok = 1) AS completed
    FROM _skill_runs
    GROUP BY skill, version
    ORDER BY last_run DESC LIMIT 5
)
SELECT r.turn AS Turn, r.skill AS Skill, substr(r.version, 1, 8) AS Version,
       s.runs AS Runs, s.completed AS OK,
       CASE r.ok WHEN 1 THEN 'completed' WHEN 0 THEN 'failed' ELSE 'unfinished' END AS Latest
FROM recent s JOIN _skill_runs r ON r.rowid = s.last_run
ORDER BY s.last_run DESC
