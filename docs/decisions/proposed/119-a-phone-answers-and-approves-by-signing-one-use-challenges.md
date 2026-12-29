# ADR-119: A phone approves anything the person's window can, by signing a one-use challenge with a key the workspace's owner let it enroll

- **Status:** Proposed
- **Date:** 2026-12-18; amended 2026-12-20 to what was built (DEV-352)
- **Owner:** Runtime, contracts and mobile maintainers
- **Related:** [Where the runtime runs, and who may reach it](../foundations.md#where-the-runtime-runs-and-who-may-reach-it) (with ADR-120, a paired window is the person on its workspace), [Remote connections and native workers](../foundations.md#remote-connections-and-native-workers), [What asks](../what-agents-may-do.md#what-asks), althar-mobile's DEVELOPMENT.md (milestone 5, "Trusted approvals"), DEV-126 (who acted, per connection), DEV-132 (answers record who gave them and from where)

## Context

A paired phone reads and talks: it has a socket's authority, so it can't answer a question, allow a permission or merge. Those are the person's word, and only the person's window gives it ([who may reach it](../foundations.md#where-the-runtime-runs-and-who-may-reach-it)). That is most of why someone wants a phone beside Althar: the agent asked something, and the person is away from the desk.

Pairing alone can't carry the person's word. The phone's connection key is an Ed25519 key that its connection signs with whenever the app connects, with no unlock each time, and a VPN, the relay, an Althar account or a biometric dialog alone proves nothing to the workspace. An app that says `biometricPassed: true` is a client saying so.

What the workspace can check is a signature: a key it enrolled, under a signing policy it knows, over exactly what is approved, made once, just now.

## Decision

A phone with an approver can do anything the person's window can, each act approved on its own. It gets a second key, its **approval key**, apart from its connection key. The workspace's owner, at its window, lets it enroll one and confirms it. Each approval is a fresh one-use challenge from the workspace, bound to one call and the state it acts on. The phone signs it after the person unlocks the key with their face, finger or passcode. The workspace checks the signature and the state before it admits the call, and keeps who approved it and from where.

### The approval key on each phone

Each platform keeps a hardware key only as P-256. The Secure Enclave has no Ed25519, and StrongBox has none either. So the approval key is ECDSA P-256 (ES256) on both, and it never replaces the Ed25519 connection key. A phone whose approval key can't be made stays connection-only; it never falls back to another kind of key and calls it the same. The key lives in althar-mobile's `modules/device-key`, beside the connection key, under its own names (`dev.althar.mobile.approval-key.<alias>` on iOS, `approval.<alias>` in the Android Keystore), so one can never replace the other.

| | iOS | Android |
| --- | --- | --- |
| Where the key is | The Secure Enclave, made permanent with `SecKeyCreateRandomKey`, never exportable. Where there is none (a simulator) the key isn't made. | StrongBox where the phone has it (`setIsStrongBoxBacked`), made again in the TEE where it has none. The Keystore says which, and so does the key's attestation. |
| What unlocks each signature | `SecAccessControl` with `.privateKeyUsage` and `.biometryCurrentSet`, or `.devicePasscode` where no face or finger is enrolled; the phone says which. Signing loads the key with an `LAContext` whose reason is the approval's, and Face ID comes up by itself. | `setUserAuthenticationRequired(true)` with `setUserAuthenticationParameters(0, AUTH_BIOMETRIC_STRONG)`, so each signature needs its own BiometricPrompt with the key's `CryptoObject`; `AUTH_DEVICE_CREDENTIAL` where the phone has no class 3 biometric. Also `setUnlockedDeviceRequired(true)`. |
| When the key stops working | It needs a passcode set (`kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly`), so removing the passcode deletes it. Adding or removing a face or finger invalidates it. | `setInvalidatedByBiometricEnrollment(true)`: a new fingerprint or face invalidates it. Removing the screen lock deletes it. |
| What the workspace verifies at enrollment | An App Attest **attestation** of a new App Attest key (`DCAppAttestService.attestKey`), made over `SHA-256(approval key's SPKI ‖ the enrollment's nonce)`. It shows that a genuine copy of Althar's app on an Apple device asked for this key and this enrollment. The approval key's storage and what unlocks it are that app's word: iOS gives no attestation of a Secure Enclave key's policy. | Key attestation, with `setAttestationChallenge` set to the enrollment's nonce. The chain to Google's roots gives the key's security level, its auth requirements, the app that made it and the phone's verified boot state. The workspace reads the policy from the chain, not from the app. |

A key is only ever described for what it is. The workspace keeps each approval key's **protection** (`strongbox`, `tee` or `secure_enclave`) and **unlock** (`biometric` or `passcode`) as enrollment showed them: Android's from the attestation, whatever the phone says; iOS's from the phone (`EnrollApprover`'s `unlock`, `passcode` where it says nothing), with `keyAttested: false` in the attestation's summary. The window shows both, and never calls a key hardware-backed unless the workspace verified that.

The workspace takes an approval key only where its attestation verifies (`packages/runtime/src/api/clients/androidAttestation.ts` and `appAttest.ts`, on DER, X.509 and CBOR readers of the runtime's own in `kit/encoding`):

- **Android.** A chain of three to ten certificates, each signed by the next, ends in a pinned Google root: the RSA root every chain since 2016 has used, and the ECDSA P-384 Key Attestation CA1 (2025). The ML-DSA root signs only post-quantum keys' chains, so it isn't pinned. The KeyDescription is on the leaf and nowhere else. The leaf's key is the enrolled key; the challenge is the nonce; the app is `dev.althar.mobile`, and its signer too once Althar's Play signing digest is configured (`androidSigners`). Neither security level is Software. In the hardware-enforced list, the key is EC P-256 for signing, generated on the phone, and needs an unlock for every use (no `noAuthRequired`, an auth type, no auth timeout); the root of trust shows a locked bootloader and a Verified boot. A screen lock allowed means `passcode`; biometric alone, `biometric`. Dates follow Google's own verifier: the leaf's are ignored, a chain the phone's maker provisioned may be past its dates, and one Google provisioned (remote key provisioning) is held to them. Anything else is refused, and the phone stays connection-only.
- **iOS.** The attestation is `[keyId, object]` (`appAttestation` in the contract, which says the key id Apple gives in base64 in base64url). Its format is `apple-appattest`; its `x5c` chains to the pinned Apple App Attestation Root CA, each certificate within its dates; its nonce extension is `SHA-256(authData ‖ clientDataHash)`; the credential's key hashes to the key id; the relying party is `59A9XM7G7P.dev.althar.mobile`; the counter is 0; and the environment is production. A development attestation is taken only by a workspace that runs as development, an unpackaged desktop; a Linux workspace never takes one.

The roots and IDs ship with the workspace, so enrollment works offline. Where the host already reaches the internet, it gives the verifier its fetch, and the workspace reads Google's attestation status list as an enrollment begins, keeping it as its Cache-Control says (between an hour and a day). It never makes enrollment wait on it; a serial the last list it read revokes is refused. The CLI serves no phones and reads none.

### The owner, and enrolling a phone

An approval key acts for the workspace's owner. The owner is who ADR-120 says: the person's window on the workspace's own computer, and a window the workspace has taken as its owner over SSH (`althar-host claim-owner`, with the service stopped). This ADR adds no owner of its own: no owner code, no recovery code and no reset. A host whose owner lost every window is claimed again over SSH, as ADR-120 says.

- **The window lets a phone enroll.** In Settings › Computers › Phones, under a paired phone, **Let it approve** makes a one-use enrollment for that phone (`CreateApproverEnrollment`, `admin`): an id and a 32-byte nonce, kept in the workspace's memory for five minutes, one per phone. Nothing is scanned: the workspace tells the change on the devices place, and the phone reads its own waiting enrollment (`GetOwnApproverEnrollment`), which only that phone can.
- **The phone enrolls itself.** It makes its approval key with the nonce as its attestation challenge, signs `althar-approver-enrollment-v1\n` and the canonical JSON of the enrollment and its key with the new key, and sends the public key (SPKI), its attestation, that signature and its unlock (`EnrollApprover`). The workspace checks the proof of possession, then the attestation, and keeps the approver. A key once taken is never taken again, even revoked.
- **The window confirms it.** The window shows the phone's key as a print the phone shows too (`approverPrint`: the fingerprint's first sixteen hex digits in fours), where it is kept and what unlocks it, and the person confirms with **Confirm** (`ConfirmApprover`, `admin`) or turns it down. Until it is confirmed it approves nothing. Both sides act: the phone alone can't enroll, and the window alone can't make a key.
- **What enrollment keeps:** the table `approvers` (migration 0128): its id (`apr_`), its `client_devices` row, the public key, the algorithm, protection, unlock, the attestation's summary, when and from which device it was enrolled, when it was confirmed and revoked, and its revision. A device has one live approver; a new one revokes the one before.

### Revocation

- **The owner stops an approver** from the window (`RevokeApprover`, `admin`), or from a phone with an approval. A phone can always stop its own approvals with no approval (`RevokeOwnApprover`), and forget the workspace.
- **Revoking a device revokes its approvers**, in the same transaction. A lost phone is revoked from the window.
- **A challenge an approver no longer backs** is refused when it is used (`ApprovalNotEnrolled`), and is gone within its minute anyway.
- **A key that stops working** (a new face or finger, a removed passcode, a new phone) makes the phone connection-only. It doesn't silently make a new key: the phone says approvals need setting up again, and enrolls a new key as above.

Every change to an approver, and an enrollment made, is told on the change feed as a change to its device (the devices place), so the window's list and the phone hear it as they hear a device paired or revoked.

### The challenge

A phone that is about to make a call the workspace would refuse it asks for a challenge (`BeginApproval`, a call, never a command, so no receipt keeps it):

```
BeginApproval { call, payload }
  → ApprovalChallenge {
      challengeId, workspaceId, deviceId, approverId,
      call, commandId,                     // the payload's command id; '' for a call that isn't a command
      payloadDigest,                       // SHA-256 of the payload's canonical JSON (RFC 8785)
      subject: { projectId?, taskId?, threadId?, attentionId?, pullRequest? },
      revision,                            // what the call acts on, as it is now
      facts,                               // what the phone shows, as data, not words; the payload among them
      nonce, issuedAt, expiresAt           // 32 random bytes; 60 seconds
    }
```

- **Bound to the exact call.** The call's name, its command id (read from the payload; a call that isn't a command, as `CreatePairingCode`, is bound by the challenge's id alone) and the digest of its canonical payload. A different answer, option or scope is another challenge. A call that wouldn't be refused (`not_needed`), or that is the workspace's computer's own, gets none.
- **Bound to the state it acts on.** `revision` is read as the challenge is made (`approvalRevisions.ts`): for an answer (a question, a permission, a stuck step, a checkout, a fix), the attention request's state and revision; for a merge, a merge when green or a push, each change link of the task at its revision, which moves with its head and its checks; for confirming or revoking an approver, or revoking a device, that row's revision. Every other call is bound by its payload's digest alone; a revision of its own for a project's rules, a setting or what can't be undone is still to come, call by call. The phone draws its approval screen from the challenge it was given, not from what it read before, so what the person approves is what the workspace will check.
- **Kept in memory, one use.** At most four outstanding per device and 256 in all, dropped on expiry, use or restart. Good for one call, from the one device and approver it was issued to. Once found, any refusal deletes it, so a signature gets one try.

The phone shows the approval screen and asks the OS to sign: on iOS `SecKeyCreateSignature` with the Secure Enclave key, which brings up Face ID itself; on Android a BiometricPrompt bound to the key's `Signature`. The signed message is the UTF-8 bytes of `althar-approval-v1\n` followed by the challenge's canonical JSON (`approvalMessage`). The phone sends the call again with its proof in a header, `x-althar-approval: <challengeId>.<base64url DER signature>` (`APPROVAL_HEADER`), so no call's payload changes. A cancelled prompt sends nothing, and the challenge expires.

### How the workspace checks it

The runtime's call middleware (`ClientAuthority`) checks the approval before any handler runs, where it already holds each call's rules. The proof never reaches a handler, and no call has a new rule. Where a socket's call is refused because a socket may not make it (`PersonRequired`) or because only the person may (`admin`), a valid approval lifts that refusal, and the call is made as the person's. It never lifts `here`: a call that is the workspace's computer's own (ADR-120) stays the window's there, with an approval too, and its challenge isn't used up. Without the header, every refusal is as it was. With one, the middleware checks that:

1. The connection is a paired device whose key is current, and it has a confirmed approver that isn't revoked.
2. The challenge exists, hasn't been used or expired, and was issued to this device and this approver.
3. The call, the command id and the payload's canonical digest are the challenge's.
4. The signature verifies with the approver's public key.
5. What the call acts on is still at the challenge's `revision`.

It uses up the challenge as the command is admitted, inside the admission that keeps its receipt, so a replay, even of the same command id, finds it gone. An approved command's receipt is the person's, so a retry of it, approved again, is answered from the receipt.

Each refusal is a code in `ErrorCode`, with facts and no words: `ApprovalRequired` for a header that doesn't read; `ApprovalExpired` for a challenge expired, used or unknown; `ApprovalStale`, carrying the new revision so the phone can show the change and ask again; `ApprovalNotEnrolled` where the device has no confirmed approver; `ApprovalRefused` for a signature that fails, a call or payload that isn't the challenge's, or an approval not needed; and `ApproverRefused` for an enrollment turned down (its attestation, its proof, a key already taken, another device's enrollment). A phone says them in its own words, and never retries a refusal unseen.

An admitted call's sender is `{ kind: 'paired_device', deviceId, approverId, challengeId }`, for that call alone. That is what DEV-126 and DEV-132 show: an answer reads as the person's, given from that phone (`decisions.sender_kind` and its device); the approver and challenge are logged with it. A turn the answer starts is the person's word, as a message from the window is.

### What a phone can approve

Anything the person's window can, but what is the workspace's computer's own (18 Dec 2026, and ADR-120 on 19 Dec). The phone is the person's, so it is not held to a lesser list. That includes:

- answering questions and permissions, allow always included, a stuck step, a held step and a checkout;
- merging, pushing, shipping, opening a pull request, skipping a review, and posting one;
- the project's rules and allow everything, naming a program to run as an agent, automations, and every setting;
- what can't be undone: forgetting a conversation, undoing a turn's files, removing a project or a task's folder, discarding drafts, publishing a repository and releases;
- who reaches the workspace: pairing devices, workers, phone access, the relay, and confirming or stopping approvers, the phone's own included.

What keeps this safe is the approval, not a list:

- **Each approval is one call.** There is no batch approval, no approval for a while, and no approval from a notification's action. A notification opens the app on the request, and the phone asks for its challenge there.
- **The person sees what they approve.** The approval screen is drawn from the challenge's facts. Where an act can't be undone, or loosens what agents may do, the screen says so first, in the phone's own words, before the OS asks for a face, finger or passcode.
- **An approver can't outlive the owner's word.** Confirming or stopping an approver from a phone takes an approval of its own, and every client hears it. The owner can always stop a phone from the window.

A phone without an approver keeps what a paired device has now, and the app shows how to set approvals up from the window.

### Clients and workspaces of other releases

`BeginApproval`, the approver calls and the codes are new, and only add to the wire. The proof is a header, so an older workspace ignores it and refuses the call as a socket's, as it does now ([clients of another version](../foundations.md#clients-of-another-version)). A phone offers approving only where its workspace's `GetConnectionInfo` lists `BeginApproval` among its calls and it has a confirmed approver there. An older phone never asks for a challenge, so it stays connection-only.

## What this does not claim

The signature shows that a key the owner confirmed, under the policy enrollment recorded, signed exactly this call and state within the last minute, after the phone's OS checked a face, finger or passcode. It doesn't show that the person read the screen, or understood it. An app or OS that is compromised can show one thing and sign another. Binding the facts in the challenge only narrows that to a phone already taken over. On iOS the key's storage and unlock are the genuine app's word, not an attestation of the key. Nor does a passcode-only phone prove anything a stolen passcode wouldn't. The window shows which phones unlock by passcode, so the owner decides.

## Alternatives turned down

- **The connection key signs approvals.** It signs every connection with no unlock, and Ed25519 can't live in either phone's hardware.
- **A biometric check in the app, sent as a flag.** The workspace can't check it.
- **WebAuthn or passkeys.** They are a good fit for a browser, and the phone could use them through the platform's passkey APIs. But a passkey syncs across the person's devices through iCloud Keychain or Google Password Manager, so the workspace couldn't know which device approved, and a synced key is outside what enrollment saw.
- **A list of what stays with the desktop.** The first draft kept rules, what can't be undone, publishing and who reaches the workspace off the phone. Turned down on 18 Dec 2026: the person wants the phone to do anything they can, and each act is approved on its own already, with what it does shown first. What stays is only what ADR-120 keeps to the workspace's own computer.
- **An owner code, a recovery code and a timed reset of the host's own.** The first draft had them for a workspace with no window. ADR-120 enrolls the owner over SSH instead, and claims it again the same way, so this ADR needs none.
- **The proof as a field of the command's payload.** It would change every command's payload, and a call that isn't a command has none to carry it. A header carries it for both, and an older workspace ignores it.
- **Approvals relayed through Althar Cloud.** The cloud would hold the person's word for a workspace it doesn't own, and the relay must stay blind ([cloud authority](../../architecture/07-persistence-security-and-cloud.md#cloud-authority)).

## Building it

Built in DEV-352 (AltharIDE/althar#1609, and althar-mobile's branch of the same name):

1. The contract: `packages/contracts/src/api/approvals.ts`, with `BeginApproval`, `CreateApproverEnrollment`, `GetOwnApproverEnrollment`, `EnrollApprover`, `ConfirmApprover`, `RevokeApprover`, `RevokeOwnApprover`, `GetOwnApprover` and `ListApprovers`; the header; the codes. The snapshot shows no call's rules changed.
2. The runtime: the `approvers` migration; the attestation checks, with their roots pinned; challenges in memory; and the middleware, with tests of each refusal, a replay, an expired and a stale challenge, a revoked approver mid-flight, and an approved answer kept as the phone's.
3. The window: approvers under each paired phone in Settings, with their print, protection and unlock, Let it approve, Confirm and Stop approvals.
4. The phone: the approval key in `modules/device-key`, the setup, and one approval step that every call the workspace refuses goes through, its screen drawn from the challenge.

Still to do:

5. Prove iOS and Android on physical devices: a StrongBox phone and a TEE-only one, a biometric change and a passcode removal, and a production App Attest object.
6. Pin Althar's Android signing certificate (`androidSigners`) once the Play signing key is known.
7. A revision of its own for the calls now bound by their payload alone, where what they act on can change between the challenge and the call.
8. Fold into [foundations](../foundations.md#where-the-runtime-runs-and-who-may-reach-it) and [what agents may do](../what-agents-may-do.md#what-asks) once accepted.
