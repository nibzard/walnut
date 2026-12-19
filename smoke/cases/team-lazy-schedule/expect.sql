SELECT schedule, agent FROM _team_schedules;
SELECT id, due_at IS NULL, repeat_seconds, prompt FROM _schedules;
SELECT name, kind, active FROM _team_agents ORDER BY name;
