SELECT json_array_length(walnut_requests()), instr(json_extract(walnut_requests(),'$[1].body.input'),'Blue comet.')>0;
SELECT instr(walnut_requests(),'private-test-value')+instr(walnut_requests(),'sample-access-token');
