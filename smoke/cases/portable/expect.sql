-- ABOUTME: Check the source after the selective export.
-- ABOUTME: Confirm that the source keeps its private data.
SELECT count(*) FROM _secrets;
SELECT count(*) FROM walnut_memory;
SELECT count(*) FROM _routines WHERE enabled;
