WITH request AS (
  SELECT date(at,'unixepoch','localtime') AS day FROM _log WHERE id=?1
), bounds AS (
  SELECT CASE ?2
    WHEN 'today' THEN day
    WHEN 'yesterday' THEN date(day,'-1 day')
    WHEN 'last week' THEN date(day,'-6 days','weekday 1','-7 days')
  END AS start FROM request
)
SELECT json_group_array(json_array(session,turn,stamp,q,a)) FROM (
  SELECT u.session,u.turn,datetime(u.at,'unixepoch','localtime') AS stamp,
    substr(question,1,200) AS q,substr(answer,1,450) AS a
  FROM bounds,_recall JOIN _log u ON u.id=_recall.rowid
  JOIN _turn_roots old ON old.turn=u.id JOIN _turn_roots current ON current.turn=?1
    AND (old.path,old.device,old.inode)=(current.path,current.device,current.inode)
  WHERE u.at>=unixepoch(start,'utc')
    AND u.at<unixepoch(start,CASE ?2 WHEN 'last week' THEN '+7 days' ELSE '+1 day' END,'utc')
  ORDER BY u.id DESC LIMIT 3
)
