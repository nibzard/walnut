SELECT kind, body->>'call_id', CASE WHEN body->>'call_id'='f1' THEN length(body->>'output')||' chars, head '||substr(body->>'output',1,6)||', tail '||substr(body->>'output',-58) ELSE body->>'output' END FROM _log WHERE kind='result' ORDER BY id;
SELECT kind, model FROM _usage ORDER BY id;
SELECT turn, call_id, seq, kind, ok FROM _wasm_effects ORDER BY turn, call_id, seq;
SELECT session, server, attached FROM _mcp_chats;
