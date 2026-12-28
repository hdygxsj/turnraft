CREATE TABLE project(id TEXT PRIMARY KEY,worktree,time_created,time_updated,sandboxes);
CREATE TABLE session(id TEXT PRIMARY KEY,project_id,slug,title,directory,version,time_created,time_updated,parent_id,time_archived,revert);
CREATE TABLE message(id TEXT PRIMARY KEY,session_id,time_created,time_updated,data);
CREATE TABLE part(id TEXT PRIMARY KEY,session_id,message_id,time_created,time_updated,data);
