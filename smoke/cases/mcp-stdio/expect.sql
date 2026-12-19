SELECT * FROM seen;
SELECT (SELECT count(*) FROM _mcp_servers),(SELECT count(*) FROM _mcp_tools),(SELECT count(*) FROM _mcp_resources),(SELECT count(*) FROM _mcp_prompts),(SELECT count(*) FROM _mcp_chats),(SELECT count(*) FROM _mcp_delegates),(SELECT count(*) FROM _mcp_oauth);
SELECT skill, section, body FROM skills WHERE skill LIKE 'mcp-%' ORDER BY 1, 2;
SELECT count(*) FROM skills;
