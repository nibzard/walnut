WITH parent AS (
    SELECT turn, at FROM _log
    WHERE kind='user' AND session NOT IN (SELECT session FROM _team_tasks WHERE session IS NOT NULL)
    ORDER BY id DESC LIMIT 1
), turns AS (
    SELECT turn FROM parent
    UNION
    SELECT t.turn FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget
    JOIN parent p ON b.scope='turn:' || p.turn
), results AS (
    SELECT json_extract(body,'$.output') AS output FROM _log
    WHERE kind='result' AND turn IN turns
), usage AS (
    SELECT u.* FROM _usage u JOIN _usage_turns t ON t.usage=u.id WHERE t.turn IN turns
)
SELECT round(e.at-p.at,3) AS seconds,
       (SELECT count(*) FROM usage) AS calls,
       (SELECT sum(tok_in-cached) FROM usage) AS uncached,
       (SELECT sum(tok_in+tok_out) FROM usage) AS tokens,
       (SELECT count(*) FROM results WHERE output LIKE 'error:%'
           OR EXISTS (SELECT 1 FROM json_each(CASE WHEN json_valid(output) THEN output ELSE '[]' END)
                      WHERE value LIKE 'error:%')) AS errors,
       (SELECT coalesce(sum(length(output)),0) FROM results) AS characters,
       (SELECT json_extract(answer,'$.delegation.choice') FROM _decisions
        WHERE turn=p.turn AND call_id='internal:route' LIMIT 1) AS advice,
       (SELECT count(*) FROM _team_tasks WHERE turn IN turns) AS delegates
FROM parent p JOIN _log e ON e.turn=p.turn AND e.kind='end';
