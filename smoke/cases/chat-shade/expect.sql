SELECT kind,json_extract(body,'$') FROM _log WHERE kind='user';
