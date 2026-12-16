SELECT s.value->>0 FROM _log l, json_each(l.body, '$."matching skills"') s WHERE l.kind = 'context' ORDER BY s.key
