-- ABOUTME: Check the release guidance in both model requests.
-- ABOUTME: Count calls to ensure local help uses no provider.
SELECT count(*),sum(json_extract(value,'$.body.input[0].content') LIKE '%/whatsnew%Walnut 0.7.2%remind me%/routine preview%/routine enable%walnut worker%/answer%--template%--share%') FROM json_each(walnut_requests());
