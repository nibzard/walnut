#ifndef WALNUT_BRIDGE_H
#define WALNUT_BRIDGE_H

#include <stddef.h>
#include <stdint.h>

int32_t walnut_prefetch(const char *path, const char *session);
int32_t walnut_hatch(const char *path, char **error_out);
int32_t walnut_inspect_json(const char *path, char **json_out, char **error_out);
int32_t walnut_inspect_session_json(const char *path, const char *session, char **json_out, char **error_out);
int32_t walnut_export(const char *source_path, const char *target_path, char **error_out);
int32_t walnut_share(const char *source_path, const char *target_path, char **error_out);
int32_t walnut_edit(const char *path, const char *edit_json, char **error_out);
int32_t walnut_chat(const char *path, const char *message, const char *api_key, char **reply_out, char **error_out);
typedef struct WalnutProgress WalnutProgress;
WalnutProgress *walnut_progress_new(void);
void walnut_progress_free(WalnutProgress *);
void walnut_progress_stop(const WalnutProgress *);
char *walnut_progress_activity(const WalnutProgress *);
char *walnut_progress_text(const WalnutProgress *);
char *walnut_progress_photos(const WalnutProgress *);
int32_t walnut_calculate(const char *path, const char *skill, int64_t value, char **json_out, char **error_out);
int32_t walnut_redraw(const char *path, int64_t view, const char *input_json, char **json_out, char **error_out);
int32_t walnut_chat_live(const WalnutProgress *progress, const char *path, const char *session, const char *message, const char *api_key, const char *image_paths_json, char **reply_out, char **error_out);
int32_t walnut_set_settings(const char *path, const char *model, const char *effort, char **error_out);
int32_t walnut_fetch_models_json(const char *api_key, char **json_out, char **error_out);
int32_t walnut_read_artifact(const char *path, int64_t artifact_id, uint8_t **bytes_out, size_t *len_out, char **error_out);
void walnut_bytes_free(uint8_t *ptr, size_t len);
void walnut_string_free(char *ptr);

#endif
