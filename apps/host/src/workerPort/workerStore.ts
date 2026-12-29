import { openWorkerStore as open } from '@althar/runtime/workerWorkspace'

export const openWorkerStore = (profile: string, workspaceId: string, now = Date.now) => open(profile, workspaceId, now)
