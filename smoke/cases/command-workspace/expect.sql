SELECT id, turn, json_extract(body,'$.output') FROM _log WHERE kind='result'
