/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* Extension ABI 1 and its optional extras (#1321). Keep in sync with src/lib.rs of the okkama-ext-abi crate;
 * tests/header.rs checks both. */
#ifndef OKKAMA_EXT_H
#define OKKAMA_EXT_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
#define OKKAMA_EXT_ABI 1
#define OKKAMA_EXT_STACK (768 * 1024)
typedef struct okk_host okk_host;
typedef struct okk_call { const okk_host *host; } okk_call;
typedef struct okk_cancel { uint32_t (*cancelled)(const struct okk_cancel *); } okk_cancel;
typedef struct { uint64_t bits, kind; } okk_slot;
enum { OKK_NONE, OKK_INT, OKK_FLOAT, OKK_BOOL, OKK_BYTE, OKK_CHAR,
       OKK_BIGINT, OKK_RAT, OKK_STRING, OKK_ARRAY, OKK_MAP, OKK_STATE };
enum { OKK_OK, OKK_FAILED, OKK_PANIC, OKK_STOPPED, OKK_BAD_TOKEN,
       OKK_BAD_KIND, OKK_BAD_SHAPE, OKK_BAD_TEXT, OKK_RANGE, OKK_UNSUPPORTED };
typedef uint32_t (*okk_sync)(okk_call *, const okk_slot *, okk_slot *);
/* An async call creates an ordinary cold Future: prepare starts on first poll.
 * prepare and complete run on the VM thread, each in a fresh call scope.
 * execute runs on a blocking pool thread without VM access. It must return.
 * OKK_OK from prepare transfers job ownership, including a null job, to the
 * runtime. For any other status the runtime does not own the pointer:
 * leave it null or free it before returning. complete never frees the job.
 * drop runs exactly once after complete, or instead of complete on cancellation,
 * a rejected successful prepare, or teardown; never concurrently with execute.
 * drop may run on the VM or a pool thread and must not use the host API.
 * cancelled() is valid only until execute returns; until then it may be called
 * from any thread, as often as needed (it reads an atomic flag). It stays 1
 * after task cancellation or the run's timeout/interrupt. Cancellation waits for execute to return,
 * skips complete, drops the job, then resolves the Future as Cancelled.
 * Tokens, call pointers and views cannot be stored in a job. Copy inputs.
 * A state payload can be read in prepare, but release may run during execute:
 * the job must retain its own ownership (e.g. an Arc clone), not a borrowed
 * raw payload pointer. State drop itself still runs only on the VM thread.
 * Native work consumes no steps; host allocations in complete obey max-memory.
 */
typedef struct {
    uint32_t (*prepare)(okk_call *, const okk_slot *, void **);
    void (*execute)(void *, const okk_cancel *);
    uint32_t (*complete)(okk_call *, void *, okk_slot *);
    void (*drop)(void *);
} okk_async;
/* Descriptor strings are NUL-terminated UTF-8 that lives as long as the process.
 * symbol is MODULE@MAJOR::NAME/ARITY, for example "small/native@0::uppercase/1".
 * MODULE is components joined by '/', NAME one component; a component is one or
 * more of A-Z a-z 0-9 _. MAJOR is decimal digits, the module's major version
 * (0 for a module without a version). ARITY is the signature's parameter count.
 * A symbol is unique among the loaded extensions; the "runtime/" namespace and
 * the symbols of the std native table are reserved.
 * signature is [async ](TYPE, ...) -> TYPE, for example "(int, @byte) -> ?string"
 * or "async (Text) -> string"; "()" takes no parameters, spaces around a TYPE
 * are allowed, ") -> " is written as shown. A TYPE is one of
 *   int, float, rat, bool, byte, char, string;
 *   @T (array of T); %K:V (map from K to V); ?T (Maybe of T, one level);
 *   a state name: short ("Text", in the symbol's module) or full, the module
 *   with '.' for '/' ("small.native::Text"), naming an entry of states;
 *   void, as the result only.
 * An async signature needs async set and sync null; any other needs sync set
 * and async null. The signature must match the Okkama declaration of the same
 * symbol (native NAME(...) is ...; in module MODULE), or binding is refused.
 * params names the parameters for `okkama ext declare`: one name per signature
 * parameter, joined by ',' (spaces allowed), "" for none; each starts with a
 * letter or _, then A-Z a-z 0-9 _, and no two are equal.
 * name names the extension; declare uses it as the module when there are no
 * exports. A state name (okk_state_type) is one or more of A-Z a-z 0-9 _,
 * unique in states, and its Okkama declaration is native object NAME; in the
 * module of the exports that use it. */
typedef struct {
    const char *symbol;
    const char *signature;
    const char *params;
    okk_sync sync;
    const okk_async *async;
} okk_export;
typedef struct { const char *name; void (*drop)(void *); } okk_state_type;
/* The first 8 bytes of a descriptor are abi and size under every ABI number,
 * so a host can refuse another ABI before reading further. A host never
 * unloads a library before the process ends. Exported symbols whose names
 * start with okkama_extension are reserved for this ABI. */
typedef struct {
    uint32_t abi, size;
    const char *name;
    const okk_export *exports;
    uint32_t export_count;
    const okk_state_type *states;
    uint32_t state_count;
} okk_extension;
extern const okk_extension okkama_extension;
/* sync, prepare, complete and state drop run on the VM thread.
 * Keep these callbacks below 1 ms; longer work belongs in async execute.
 * VM-thread callbacks have at least OKKAMA_EXT_STACK (786432 bytes / 768 KiB)
 * of stack: runtime STACK_HEADROOM (1 MiB) minus JIT MAX_FRAME (256 KiB).
 * Tokens and views expire on return.
 * Scalars are bits (INT: signed i64, FLOAT: binary64); other bits are tokens.
 * Input buffers are copied. Null is allowed only for an empty input.
 * Output pointers must be writable. No exceptions or longjmp across the ABI.
 * fail sets a pending failure; the callback must return OKK_FAILED.
 * BAD_TOKEN, BAD_KIND and BAD_SHAPE are sticky contract faults, even if ignored.
 * BAD_TEXT (invalid UTF-8) and RANGE (data/bounds errors) are recoverable;
 * returning either status from the callback is a contract fault.
 * Host allocation beyond the run's memory budget sets sticky STOPPED.
 * bigint magnitudes are unsigned big-endian, signs -1/0/1. Leading zeroes
 * are accepted; sign 0 requires a zero magnitude. Values fitting i64 are INT.
 * bigint_read accepts INT or BIGINT; the view lasts until callback return.
 * rat_parts produces normalized int slots; rat_new reduces, makes the
 * denominator positive, and returns RANGE for zero denominator.
 * bytes_reserve returns zeroed writable bytes and an ARRAY slot. The buffer
 * stays writable until callback return, including after other host calls.
 * array_new requires one element shape; empty arrays fit every array type.
 * array_get checks the index; array_read copies count slots from start.
 * map_new requires one key shape and one value shape; duplicate keys are RANGE.
 * map_entries copies the first count keys and values in key order; count
 * beyond map_len is RANGE. Empty input/output buffers may be null.
 * Maybe is NONE (bits = 0) or its inner slot, never a token for the wrapper.
 * State types are pointers into this extension's states table; names are short
 * native object names in the export's module. Payloads are opaque, including null.
 * Successful state_new transfers the payload: drop runs exactly once on this
 * runtime's VM thread at release, dead-cell sweep, or runtime teardown.
 * On failure state_new leaves payload ownership with the caller.
 * bytes is the native memory the payload holds (at most UINT32_MAX): the host
 * counts it until the payload drops. States carry no language ownership token.
 * state_get/release require the same type; a foreign type is a contract fault.
 * After release both set NativeFailure already_closed and return OKK_FAILED.
 * Unimplemented entries return OKK_UNSUPPORTED without changing outputs. */
struct okk_host {
    uint32_t (*text)(okk_call *, okk_slot, const uint8_t * *, size_t *);
    uint32_t (*bytes)(okk_call *, okk_slot, const uint8_t * *, size_t *);
    uint32_t (*text_new)(okk_call *, const uint8_t *, size_t, okk_slot *);
    uint32_t (*bytes_new)(okk_call *, const uint8_t *, size_t, okk_slot *);
    uint32_t (*bytes_reserve)(okk_call *, size_t, uint8_t * *, okk_slot *);
    uint32_t (*bigint_read)(okk_call *, okk_slot, int32_t *, const uint8_t * *, size_t *);
    uint32_t (*bigint_new)(okk_call *, int32_t, const uint8_t *, size_t, okk_slot *);
    uint32_t (*rat_parts)(okk_call *, okk_slot, okk_slot *, okk_slot *);
    uint32_t (*rat_new)(okk_call *, okk_slot, okk_slot, okk_slot *);
    uint32_t (*array_len)(okk_call *, okk_slot, size_t *);
    uint32_t (*array_get)(okk_call *, okk_slot, size_t, okk_slot *);
    uint32_t (*array_read)(okk_call *, okk_slot, size_t, okk_slot *, size_t);
    uint32_t (*array_new)(okk_call *, const okk_slot *, size_t, okk_slot *);
    uint32_t (*map_len)(okk_call *, okk_slot, size_t *);
    uint32_t (*map_entries)(okk_call *, okk_slot, okk_slot *, okk_slot *, size_t);
    uint32_t (*map_new)(okk_call *, const okk_slot *, const okk_slot *, size_t, okk_slot *);
    uint32_t (*state_new)(okk_call *, const okk_state_type *, void *, size_t, okk_slot *);
    uint32_t (*state_get)(okk_call *, okk_slot, const okk_state_type *, void * *);
    uint32_t (*state_release)(okk_call *, okk_slot, const okk_state_type *);
    uint32_t (*fail)(okk_call *, const uint8_t *, size_t, const uint8_t *, size_t);
    uint32_t (*interrupted)(okk_call *, uint32_t *);
};
/* Extras (#1321) begin. Optional additions next to ABI 1, by name: the
 * descriptor, okk_host, the callbacks and OKKAMA_EXT_ABI 1 do not change.
 * okkama_extension_attach is optional. A host that knows it calls it once per
 * process for this library, on the thread that loads the library, after the
 * descriptor is accepted and before any other callback of the library.
 * okk_extras: size is the bytes of this table as this host built it; revision
 * is the number of the last revision this host implements (0: no entries).
 * Entries follow: function pointers only, appended only, never moved, never
 * removed. Revision 0 has none; revision 1 adds cancel_watch and
 * cancel_unwatch; revision 2 the bytes_ entries.
 * 1. An entry is present when offsetof(entry) + sizeof(pointer) <= extras->size
 *    and the pointer is not null. A host may null an entry it cannot offer on
 *    a platform or in a mode.
 * 2. Every entry is optional. An extension that needs one and does not find it
 *    takes its ABI 1 fallback. A requirement that cannot fall back is ABI 2,
 *    not an entry.
 * 3. The table lives as long as the process. The extension may keep the
 *    pointer.
 * 4. attach returns OKK_OK. Any other status refuses the library with a load
 *    error that names it. The Rust SDK's export always returns OKK_OK.
 * 5. A host calls attach before any prepare, sync callback, execute or state
 *    drop of that library, in any runtime of the process.
 * 6. An old host never calls it; a new host that does not find the symbol goes
 *    on as before: the library is plain ABI 1.
 * 7. Each entry's comment states its threads, how often it may be called and
 *    what it may not do. Nothing is inherited from okk_host's rules.
 * 8. Versions: a new revision of the table is an SDK patch release (0.1.x) and
 *    a host minor change.
 * attach itself has no call (it cannot use okk_host), must return and must not
 * unwind. Never copy the table or read past size. */
#define OKK_EXTRAS_REVISION 2
typedef void (*okk_notify)(void *);
typedef struct okk_extras {
    uint32_t size, revision;
    /* Revision 1 (#1289). Any thread, while execute of the call that got
     * cancel runs. Ask to be told when the cancellation is requested.
     * notify(data) is called at most once: at once, inside this call, when it
     * is already requested; otherwise on the thread that requests it. It must
     * be short, must not block and must not call the host. notify must not
     * call cancel_watch or cancel_unwatch: it runs under the registration's
     * lock, so either would hang (on the VM thread for a task cancellation);
     * the host refuses them there (OKK_RANGE, and nothing). OKK_OK:
     * registered, or already told. OKK_UNSUPPORTED: this call cannot notify;
     * poll as before. OKK_RANGE: a null cancel or notify, or a call from
     * inside a notify; nothing registered. One registration per call; a
     * second replaces the first. A host
     * tells a task cancellation at once and a run interruption (timeout,
     * interrupt) within 2 ms. */
    uint32_t (*cancel_watch)(const okk_cancel *cancel, okk_notify notify, void *data);
    /* Revision 1 (#1289). Any thread. Ends the registration. When it returns,
     * notify is not running and will not run. The extension calls it before
     * execute returns if it registered. */
    void (*cancel_unwatch)(const okk_cancel *cancel);
    /* Revision 2 (#1300): large @byte values without a copy on the VM thread.
     * VM thread, in prepare or a sync callback. Keep value, an immutable
     * @byte, readable after this callback returns: data and len stay valid
     * until bytes_release(pin). OKK_UNSUPPORTED when the value is small or not
     * flat bytes (always in checked mode): copy it as before. The value stays
     * alive while pinned. */
    uint32_t (*bytes_retain)(okk_call *call, okk_slot value, const uint8_t **data, size_t *len, void **pin);
    /* Revision 2. Any thread, exactly once per pin, also after the runtime
     * ended. After it the bytes may not be read. */
    void (*bytes_release)(void *pin);
    /* Revision 2. Any thread. A writable block of len bytes (uninitialised)
     * and its handle. OKK_UNSUPPORTED for a small len: use bytes_new.
     * OKK_RANGE past the length limit (4 GiB) or when no memory is left. */
    uint32_t (*bytes_alloc)(size_t len, uint8_t **data, void **block);
    /* Revision 2. VM thread, in complete or a sync callback. The first used
     * bytes of the block become the @byte, without a copy. The block is
     * consumed whatever the status: OKK_RANGE when used exceeds its length,
     * OKK_STOPPED past the run's memory budget. */
    uint32_t (*bytes_finish)(okk_call *call, void *block, size_t used, okk_slot *result);
    /* Revision 2. Any thread. Give back a block that will not be finished. */
    void (*bytes_discard)(void *block);
} okk_extras;
typedef uint32_t (*okk_attach)(const okk_extras *);
uint32_t okkama_extension_attach(const okk_extras *extras);
/* Extras (#1321) end. */
#ifdef __cplusplus
}
#endif
#endif
