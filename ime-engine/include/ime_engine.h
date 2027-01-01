#ifndef FUMO_IME_ENGINE_H
#define FUMO_IME_ENGINE_H
/* Build ime-engine with Cargo feature `c-api` to export this standalone ABI. */
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct FumoImeEngine FumoImeEngine;
typedef struct { uint8_t *data; size_t len; } FumoBytes;

uint32_t fumo_ime_abi_version(void);
/* storage_path: valid UTF-8, or NULL for memory-only operation.
 * error_out must be writable. On failure, free its message with string_free. */
FumoImeEngine *fumo_ime_create(const char *storage_path, char **error_out);
/* ABI v2: request/result are MessagePack using the library's Request/Response
 * schema with UTF-8 strings. Returns a map {"Ok": response} or {"Err": message}.
 * request must point to len readable bytes; no terminating NUL is needed.
 * Free every returned buffer with bytes_free (never free()/delete[]).
 * Calls on the same handle must be serialized. Platform encodings are the
 * caller's responsibility. */
FumoBytes fumo_ime_request(FumoImeEngine *engine, const uint8_t *request, size_t len);
void fumo_ime_bytes_free(FumoBytes bytes);
void fumo_ime_destroy(FumoImeEngine *engine);
void fumo_ime_string_free(char *string);

#ifdef __cplusplus
}
#endif
#endif
