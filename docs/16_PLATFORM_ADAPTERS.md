# 16 — Platform input adapters (Windows TSF, macOS InputMethodKit)

The wire protocol and the safety rules live in `crates/ime_proto` and
`docs/15_UIUX_CONTRACT.md`. Linux/Fcitx 5 is implemented in `packaging/fcitx5`
and `crates/ime_service`. This document is the **specification** for the other
two platforms; no Windows or macOS adapter is built or claimed by this repository.
An empty directory, a stub adapter, or a “supported” claim without a host build
is forbidden.

## Common lifecycle

```
adapter connect ── Hello{role:Adapter, adapter_nonce, platform}
service ────────── HelloAck{service_nonce, state}
focus gained ───── Context{nonce, context_id, focus_epoch, active, editable,
                           secure, program, caps}
context accepted ─ ContextAck{accepted, reason?}
user arms ──────── Arm{nonce, focus_epoch}
                    → service: Start{now,caps}; Status{armed:true}
keys ───────────── Key{nonce, focus_epoch, key, pressed, repeat, t_us}
engine text ────── Commit{nonce, focus_epoch, commit_id, text, token_kind}
adapter result ─── Ack{nonce, focus_epoch, commit_id, status}
focus lost/secure ─ Disarm{nonce, focus_epoch} → service clears queue/pending
```

Rules, identical on every platform:

1. `focus_epoch` must equal the service's current epoch for `Arm`, `Key`,
   `Ack`, `Disarm`; a stale epoch is rejected and never commits.
2. A key is never converted to text by the adapter. Only a complete
   `EngineEffect::Text` produces one `Commit`.
3. `commit_id` is service-issued and monotonic. Duplicate acks are idempotent;
   unknown or expired ids are rejected.
4. Before inserting text the adapter re-checks: live context identity, adapter
   nonce, service nonce, focus epoch, focus, secure/read-only capability flags,
   and that the context was not destroyed. Any mismatch -> `Ack{RejectedBeforeSubmit}`
   and **no API call**.
5. After a successful insertion -> `Ack{SubmittedToClient}`. On an unknown
   exception -> `Ack{UnknownDelivery}`; the service disarms and never retries.
6. A disconnected adapter (or service restart) yields a new nonce; old acks are
   never accepted.
7. External undo/delete is **not implemented**. `UndoToken`, `DeleteGrapheme`
   and `CancelPrefix` are answered with `Reject{reason}` and the editor keeps
   its own undo. This is a designed limitation, not a failed test.
8. No raw committed text in logs or storage; only ids, epochs, statuses, counts.
   No network listener.

## Capability flags

`AdapterCaps { preedit, surrounding_text, commit_with_cursor, secure }` is sent
with every `Context`. `secure` means the platform reports a password/sensitive
field. The adapter must also consult its own native capability query before
committing; the two must agree.

## Windows TSF

| Piece | Contract |
|---|---|
| Entry | `ITfTextInputProcessorEx::ActivateEx` / `Deactivate` |
| Manager | `ITfThreadMgr`, `ITfDocumentMgr`, `ITfContext` |
| Focus | `ITfThreadMgrEventSink::OnSetFocus` -> `Context` with a new `focus_epoch` |
| Secure/read-only | `ITfContext::GetSelection` + `TF_SELECTION`/`TS_STATUS_*`; a password edit or `TF_DISABLED` sets `secure=true` and disarms |
| Keys | `ITfKeyEventSink::OnKeyDown/OnKeyUp`; map physical scan codes (not the current keyboard layout) to protocol key names |
| Commit | `ITfEditSession::DoEditSession` -> `ITfInsertAtSelection::InsertTextAtSelection` with `TF_IAS_NOQUERY`; UTF-16 with surrogate pairs preserved |
| Ack | after the edit session returns `S_OK` -> `SubmittedToClient`; a rejected/aborted edit session -> `RejectedBeforeSubmit` |
| Preedit | `ITfContext` display attribute only when the client advertises it; digits/outline only |
| Forbidden | `SendInput`, synthetic keyboard events, clipboard tricks |

`Platform::WindowsTsf` carries the identity. The service, protocol and engine
are unchanged; only this adapter process differs. Live Word/Notepad evidence is
`NOT_RUN` until executed on Windows.

## macOS InputMethodKit

| Piece | Contract |
|---|---|
| Entry | `IMKServer` with the input method bundle's connection name |
| Controller | `IMKInputController`; `activateServer:` / `deactivateServer:` map to `Context`/`Arm` and `Disarm` |
| Focus | client change notification -> new `focus_epoch` |
| Secure | `NSSecureTextField`/`isSecureEventInputEnabled` -> `secure=true`, disarm |
| Keys | `handleEvent:client:` with physical key codes, not the layout-dependent character |
| Commit | `insertText:replacementRange:` on the input controller; UTF-16 with surrogate pairs |
| Ack | after `insertText:` returns -> `SubmittedToClient`; if the client is gone or the call throws -> `UnknownDelivery` |
| Preedit | `setMarkedText:selectionRange:replacementRange:` only when the client supports marked text; digits/outline only |
| Forbidden | Accessibility `CGEvent` keystroke injection, synthetic typing |

`Platform::MacOsImk` carries the identity. Live Pages/TextEdit evidence is
`NOT_RUN` until executed on macOS.

## Build and evidence policy

- A platform adapter is “built” only when its host toolchain produced the binary
  and the addon/input-method entry symbol is present.
- Until then, the package manifest records `tsf: NOT_BUILT` and
  `imk: NOT_BUILT` with the reason; no placeholder library ships.
- The Linux Fcitx 5 build is a separate local gate (`scripts/build-fcitx5-addon.sh`);
  live LibreOffice/Word/browser and secure-field checks remain `NOT_RUN` unless
  actually executed on the target compositor.
