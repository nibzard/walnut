SELECT substr(json_extract(body,'$.output'),1,51) FROM _log WHERE kind = 'result' ORDER BY id;
