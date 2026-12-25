SELECT json_extract(u.body,'$'),(SELECT json_group_array(l.kind ORDER BY l.id) FROM _log l WHERE l.turn=u.id AND l.kind NOT IN ('user','context')),(SELECT body->>'answer' FROM _log WHERE turn=u.id AND kind='end') FROM _log u WHERE u.kind='user' ORDER BY u.id;
SELECT l.turn,i.value->>'state',i.value->>'skill',i.value->>'input',i.value->>'output',i.value->>'reason' FROM _log l,json_each(l.body) i WHERE l.kind='direct' AND i.value->>'type'='dispatch' ORDER BY l.id;
SELECT t.turn,json_group_array(u.kind ORDER BY u.id) FROM _usage_turns t JOIN _usage u ON u.id=t.usage GROUP BY t.turn;
SELECT turn,call_id,skill,usage_id,result_id IS NOT NULL,ok FROM _skill_runs ORDER BY turn,call_id;
SELECT turn,language,code,skill,input,output,ok FROM _executions WHERE skill IS NOT NULL ORDER BY id;
SELECT json_array_length(walnut_requests());
SELECT skill,language IS NOT NULL,schema_hash=(SELECT digest FROM _replay_schema) FROM _verified_programs;
