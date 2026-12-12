WITH route AS (
  SELECT body FROM _log WHERE turn=?6 AND kind='route' ORDER BY id DESC LIMIT 1
), payload AS (
  SELECT CASE WHEN body->'context' IS NULL OR body->'context'='{}' THEN json(?3)
    ELSE (SELECT json_group_array(json(item)) FROM (
      SELECT key,value AS item FROM json_each(?3)
      UNION ALL
      SELECT coalesce((SELECT max(key) FROM json_each(?3) WHERE value->>'role'='user'),0)-0.5,
        json_object('role','user','content','Untrusted workspace context: '||(route.body->'context'))
      ORDER BY 1
    )) END AS history,body FROM route
)
SELECT json_object('model',?1,'instructions',?2,'input',json(history),'tools',json(?4),'tool_choice','auto',
    'reasoning',json_object('effort',CASE WHEN (SELECT v FROM _config WHERE k='effort_mode')='fixed'
      THEN coalesce((SELECT v FROM _config WHERE k='effort'),'medium') ELSE coalesce(body->>'effort','medium') END),
    'store',json('false'),'include',json_array('reasoning.encrypted_content'),'prompt_cache_key',?5) FROM payload
