SELECT session, s.value->>0 FROM _log l, json_each(l.body, '$."matching skills"') s
WHERE l.kind='context' AND session LIKE 'agent-team-%' AND s.value->>0='local_files';
