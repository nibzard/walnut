SELECT kind, body->>'call_id', body->>'output' FROM _log ORDER BY id;
SELECT kind, model, tok_in, tok_out, secs IS NOT NULL FROM _usage ORDER BY id;
SELECT path, kind, size FROM fs_entries ORDER BY path;
SELECT turn, sql FROM _undo ORDER BY id;
SELECT session, server, attached FROM _mcp_chats;
