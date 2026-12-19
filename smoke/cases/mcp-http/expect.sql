SELECT v.key, v.value->>'$[0]', v.value->>'$[1]', v.value->>'$[3]',
       (SELECT group_concat(key || '=' || value, ' ') FROM (SELECT key, value FROM json_each(v.value, '$[4]') ORDER BY key))
FROM json_each(walnut_routes()) v;
SELECT name, argv, substr(url, instr(url, '/mcp')), env, headers, policy, auto, title, version, protocol, instructions, error FROM _mcp_servers ORDER BY name;
SELECT server, name, title, description, input_schema, read_only, destructive, idempotent FROM _mcp_tools ORDER BY server, name;
SELECT * FROM _mcp_resources;
SELECT server, name, skill, section, imported = upstream, upstream FROM _mcp_prompts;
SELECT skill, section, body FROM skills WHERE skill LIKE 'mcp-%';
