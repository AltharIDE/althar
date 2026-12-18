# ADR-119: A phone approves anything the person's own window can, by signing a one-use challenge with a key enrolled by the workspace's owner

- **Status:** Proposed
- **Date:** 2026-12-18
- **Owner:** Runtime, contracts and mobile maintainers
- **Related:** [Where the runtime runs, and who may reach it](../foundations.md#where-the-runtime-runs-and-who-may-reach-it), [Remote connections and native workers](../foundations.md#remote-connections-and-native-workers), [What asks](../what-agents-may-do.md#what-asks), althar-mobile's DEVELOPMENT.md (milestone 5, "Trusted approvals"), DEV-126 (who acted, per connection), DEV-132 (answers record who gave them and from where), and the task "A paired window is the person on its home"

## Context

A paired phone reads and talks: it has a socket's authority, so it can't answer a question, allow a permission or merge. Those are the person's word, and only the person's own window gives it ([who may reach it](../foundations.md#where-the-runtime-runs-and-who-may-reach-it)). That is most of why someone wants a phone beside Althar: the agent asked something, and the person is away from the desk.

Pairing alone can't carry the person's word. The phone's connection key is an Ed25519 key that its connection signs with whenever the app connects, with no unlock each time, and a VPN, the relay, an Althar account or a biometric dialog alone proves nothing to the workspace. An app that says `biometricPassed: true` is a client saying so.

What the workspace can check is a signature: a key it enrolled, under a signing policy it knows, over exactly what is approved, made once, just now.

## Decision

A phone with an approver can do anything the person's own window can, each act approved on its own. It gets a second key, its **approval key**, apart from its connection key. The workspace's owner enrolls it. Each approval is a fresh one-use challenge from the workspace, bound to one command and the state it acts on. The phone signs it after the person unlocks the key with their face, finger or passcode. The workspace checks the signature and the state before it admits the command, and keeps who approved it and from where.

### The approval key on each phone

Each platform keeps a hardware key only as P-256. The Secure Enclave has no Ed25519, and StrongBox has none either. So the approval key is ECDSA P-256 (ES256) on both, and it never replaces the Ed25519 connection key. A phone whose approval key can't be made stays connection-only, as now; it never falls back to another kind of key and calls it the same.

| | iOS | Android |
| --- | --- | --- |
| Where the key is | The Secure Enclave (`kSecAttrTokenIDSecureEnclave`), never exportable. Every iPhone the app supports has one. | StrongBox where the phone has it (`setIsStrongBoxBacked`), otherwise the TEE. The Keystore says which, and so does the key's attestation. |
| What unlocks each signature | `SecAccessControl` with `.privateKeyUsage` and `.biometryCurrentSet`. A phone with no Face ID or Touch ID enrolled makes it with `.devicePasscode`, and the enrollment says so. | `setUserAuthenticationRequired(true)` with `setUserAuthenticationParameters(0, AUTH_BIOMETRIC_STRONG)`, so each signature needs its own BiometricPrompt with the key's `CryptoObject`. A phone without a class 3 biometric uses `AUTH_DEVICE_CREDENTIAL`, and the enrollment says so. Also `setUnlockedDeviceRequired(true)`. |
| When the key stops working | It needs a passcode set (`kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly`), so removing the passcode deletes it. Adding or removing a face or finger invalidates it. | `setInvalidatedByBiometricEnrollment(true)`: a new fingerprint or face invalidates it. Removing the screen lock deletes it. |
| What the workspace can verify at enrollment | An App Attest assertion (`DCAppAttestService`) over the enrollment challenge and the approval key's public key. It shows that a genuine copy of Althar's app on an Apple device made the request. The key's access control is that app's word: iOS gives no attestation of a Secure Enclave key's policy. | Key attestation, with `setAttestationChallenge` set to the enrollment challenge. The chain to Google's roots gives the key's security level (StrongBox, TEE or software), its auth requirements, and the phone's verified boot state. The workspace reads the policy from the chain, not from the app. |

A key is only ever described for what it is. The workspace keeps each approval key's **protection** (`strongbox`, `tee`, `secure_enclave`, or `software`) and **unlock** (`biometric` or `passcode`) as enrollment proved them. Android's come from the attestation, and iOS's from the app, with the App Attest result beside them. The person's window shows both. It never calls a key hardware-backed unless the workspace verified that.

The workspace takes an approval key only where:

- On Android, the attestation chain verifies, the key is StrongBox or TEE, it needs authentication for every use, and the verified boot state is `Verified`. A software key, an unlocked bootloader, or a chain that doesn't verify is refused, and the phone stays connection-only.
- On iOS, the App Attest attestation verifies against Apple's App Attest root for Althar's team and bundle ID, in the production environment. A development build is accepted only by a workspace that runs as development.

The roots and IDs ship with the workspace, so enrollment works offline. The workspace reads no revocation list over the network. It refreshes the Android attestation revocation list only where it already reaches the internet, and never makes enrollment wait on it.

### The owner, and enrolling a phone

An approval key acts for the workspace's owner, the person the profile pins as owner. Only the owner enrolls one.

- **On the person's own computer**, the desktop app's own window is the owner, as it is today. The person turns approvals on for a phone in Settings, under the paired device: the window shows a QR code with a one-use enrollment challenge, valid for five minutes. The phone, already paired, scans it, makes its approval key, and sends the public key, its attestation and a signature with the new key over the challenge, on its authenticated connection. The window then shows the phone's name, the key's fingerprint, its protection and unlock. The person confirms with **Let this phone approve** (`ConfirmApprover`, `admin`). Both sides must act: the phone alone can't enroll, and neither can the window.
- **On a workspace of its own (`apps/host`)**, no window is the person by being there. The first owner is claimed once. The host's operator runs `althar-host owner code`, through the private socket, which prints a one-use owner code for ten minutes. The workspace issues it only while it has no owner. The phone or desktop that pairs with it becomes the first owner client, and its approval key is enrolled in the same exchange. The host logs the claim with the device's name and fingerprint. A lead's sandbox lets no socket but the SSH agent's through ([the sandbox](../what-agents-may-do.md#the-sandbox-is-the-boundary)), so a sandboxed agent can't claim it. Where no sandbox holds, the claim is only as safe as the OS user, and the host's README says so. After the first claim, each new approver is enrolled as above, confirmed with an approval from an existing owner device in place of the window's press.
- **What enrollment keeps:** a new table, `approvers`, made by its own migration: its id, the `client_devices` row it belongs to, the public key (SPKI), the algorithm, protection, unlock, the attestation's summary, when and by whom it was enrolled, and when it was revoked. Revoking a device revokes its approvers.

### Revocation and recovery

- **The owner revokes an approver from the window** (`RevokeApprover`, `admin`), or from another owner device with an approval. A phone can always revoke its own approver and its own pairing, with no approval: Forget this workspace. Revocation ends the device's live connections, voids its outstanding challenges at once, and turns away every approval it signed but hadn't sent.
- **A lost phone** is revoked from the window, or from another owner device. Its connection key goes too, unless the person keeps it connection-only.
- **A key that stops working** (a new face or finger, a removed passcode, a restored or new phone) makes the phone connection-only. It doesn't silently make a new key. The phone says approvals need turning on again, and enrolls a new key as above, confirmed by the owner. Any drafts it holds stay, because answering is what changed, not reading.
- **A host's owner who has lost every owner device** recovers with the recovery code. The workspace shows it once, at the first claim, and keeps only its scrypt hash. `althar-host owner recover` takes the code and issues a new owner code. Without the recovery code, `althar-host owner reset` takes effect only after 72 hours. Meanwhile every owner device is told, and any of them can cancel the reset with an approval. When it takes effect, the old approvers are revoked and the workspace waits for a claim, as at first. The desktop's own profile needs no recovery: its window is the owner.

### The challenge

A phone that is about to do something only the person may asks for a challenge (`BeginApproval`, a call, never a command, so no receipt keeps it):

```
BeginApproval { call, commandId, payload }
  → ApprovalChallenge {
      challengeId, workspaceId, deviceId, approverId,
      call, commandId, payloadDigest,      // SHA-256 of the payload, RFC 8785 canonical JSON
      subject: { projectId, taskId?, threadId?, attentionId?, pullRequest? },
      revision,                            // what the command acts on, as it is now
      facts,                               // what the phone shows, as data, not words
      nonce, issuedAt, expiresAt           // 32 random bytes; 60 seconds
    }
```

- **Bound to the exact call.** The call's name, the command id the phone will send (empty for a call that isn't a command, as `CreatePairingCode`, where the challenge id alone binds it), and the digest of its canonical payload. A different answer, option or scope is another challenge.
- **Bound to the state it acts on.** `revision` is what the command would change, read at that moment. For a question or a permission, it is the attention request's id and its current revision. For a merge, it is the pull request's head commit and the checks the person saw. For a stuck step, it is the attempt and its state. For a change to the project's rules, it is the rules' current version; for removing a project, a task's folder or a conversation, the thing as it stands; for a device, a worker or an approver, its row. The `facts` are what the phone shows on its approval screen: the question and the options picked, the command and folder a permission names, the pull request, its head and its checks, the rule as it is and as it will be, and what goes for good where it can't be undone. The phone draws the screen from the challenge it was given, not from what it read before, so what the person approves is what the workspace will check.
- **Kept in memory, one use.** The workspace keeps outstanding challenges in memory, at most a few per device, and drops them on expiry, use, revocation or restart. A challenge is good for one command from the one device and approver it was issued to.

The phone shows the approval screen and asks the OS to sign. On iOS, that is `SecKeyCreateSignature` with the Secure Enclave key, which brings up Face ID itself. On Android, it is a BiometricPrompt bound to the key's `Signature`. The signed message is the UTF-8 bytes of `althar-approval-v1\n` followed by the challenge's canonical JSON. The phone then sends the command with its proof beside its command id, `approval: { challengeId, signature }`. A cancelled prompt sends nothing, and the challenge expires.

### How the workspace checks it

The runtime's call middleware checks the approval before any handler runs, where it already holds each call's rules. The proof never reaches the handler. No call needs a new rule: every call a socket may not make (no `socket: true`), and every `admin` call, takes an approval from a paired device, and with one it is made as the person's own window would make it. In this order, the middleware checks that:

1. The connection is a paired device whose key is current, and it has an approver that isn't revoked.
2. The challenge exists, hasn't been used, hasn't expired, and was issued to this device and this approver.
3. The call, the command id and the payload's canonical digest are the challenge's.
4. The signature verifies with the approver's public key.
5. What the call acts on is still at the challenge's `revision`: the attention is open and unchanged, the pull request's head and checks are the same, the step is where it was, and the rules, the row or the thing it removes are as the challenge read them.

It then uses up the challenge in the same transaction that admits the command and keeps its receipt, so a replay, even of the same command id, finds it gone.

Each refusal is a code in `ErrorCode`, with facts and no words. `ApprovalRequired` means the call needs an approval and none came. `ApprovalExpired` covers a challenge expired or unknown. `ApprovalStale` means what it acts on changed, and it carries the new revision so the phone can show the change and ask again. `ApprovalNotEnrolled` means the device has no current approver, and `ApprovalRefused` covers a signature that fails. A phone says them in its own words, and never retries a refusal unseen.

An admitted command records its sender as `{ kind: 'paired_device', deviceId, approverId, challengeId }`. That is what DEV-126 and DEV-132 show: the answer reads as the person's, given from that phone. A turn the answer starts is the person's word, as a message from the window is.

### What a phone can approve

Anything the person's own window can (18 Dec 2026). The phone is the person's, so it is not held to a lesser list. That includes:

- answering questions and permissions, allow always included, a stuck step, a held step and a checkout;
- merging, pushing, shipping, opening a pull request, skipping a review, and posting one;
- the project's rules and allow everything, naming a program to run as an agent, automations, and every setting;
- what can't be undone: forgetting a conversation, undoing a turn's files, removing a project or a task's folder, discarding drafts, publishing a repository and releases;
- who reaches the workspace: pairing devices, workers, phone access, the relay, and enrolling or revoking approvers, the phone's own included.

What keeps this safe is the approval, not a list:

- **Each approval is one call.** There is no batch approval, no approval for a while, and no approval from a notification's action. A notification opens the app on the request, and the phone asks for its challenge there.
- **The person sees what they approve.** The approval screen is drawn from the challenge's facts. Where an act can't be undone, or loosens what agents may do, the screen says so first, in the phone's own words, before the OS asks for a face, finger or passcode.
- **An approver can't outlive the owner's word.** A phone that enrolls another approver, or revokes one, does it with an approval of its own, and every owner client is told. The owner can always revoke a phone from the window.

A phone without an approver keeps what a paired device has now, and the app shows where to approve instead.

### Clients and workspaces of other releases

`BeginApproval`, the approver calls and the codes are new. `approval` is an optional field beside the command id, so an older workspace drops it and refuses the command as a socket's, as it does now ([clients of another version](../foundations.md#clients-of-another-version)). A phone offers approving only where its workspace's `GetConnectionInfo` lists `BeginApproval` among its calls and has an approver for it. An older phone never asks for a challenge, so it stays connection-only.

## What this does not claim

The signature shows that a key the owner enrolled, under the policy enrollment recorded, signed exactly this command and state within the last minute, after the phone's OS checked a face, finger or passcode. It doesn't show that the person read the screen, or understood it. An app or OS that is compromised can show one thing and sign another. Binding the facts in the challenge only narrows that to a phone already taken over. Nor does a passcode-only phone prove anything a stolen passcode wouldn't. The window shows which phones unlock by passcode, so the owner decides.

## Alternatives turned down

- **The connection key signs approvals.** It signs every connection with no unlock, and Ed25519 can't live in either phone's hardware.
- **A biometric check in the app, sent as a flag.** The workspace can't check it.
- **WebAuthn or passkeys.** They are a good fit for a browser, and the phone could use them through the platform's passkey APIs. But a passkey syncs across the person's devices through iCloud Keychain or Google Password Manager, so the workspace couldn't know which device approved, and a synced key is outside what enrollment saw. They may come back for a paired desktop window, where the next task decides how a window is the person.
- **A list of what stays with the desktop.** The first draft kept rules, what can't be undone, publishing and who reaches the workspace off the phone. Turned down on 18 Dec 2026: the person wants the phone to do anything they can, and each act is approved on its own already, with what it does shown first.
- **Approvals relayed through Althar Cloud.** The cloud would hold the person's word for a workspace it doesn't own, and the relay must stay blind ([cloud authority](../../architecture/07-persistence-security-and-cloud.md#cloud-authority)).

## Building it

1. The contract: `packages/contracts/src/api/approvals.ts`, with `BeginApproval`, `EnrollApprover`, `ConfirmApprover`, `RevokeApprover` and `ListApprovers`; `approval` beside the command id; and the codes. The snapshot shows no call's rules changed.
2. The runtime: the `approvers` migration; the attestation checks (Android's chain and Apple's App Attest, with their roots pinned); challenges in memory; and the middleware, with tests of each refusal, a replay, an expired and a stale challenge, and a revoked approver mid-flight.
3. The window: approvers under each paired device in Settings, with their protection and unlock, Let this phone approve, and revoking.
4. The host: `althar-host owner code`, `recover` and `reset`.
5. The phone (Mobile 0.2): the approval key in `modules/device-key`, beside the connection key and checked twice as native code is; the approval screen drawn from the challenge; answering and merging first, then the rest of what the window does. iOS and Android are each proved on physical devices, with a biometric change and a passcode removal.
6. Fold into [foundations](../foundations.md#where-the-runtime-runs-and-who-may-reach-it) and [what agents may do](../what-agents-may-do.md#what-asks) once accepted.
