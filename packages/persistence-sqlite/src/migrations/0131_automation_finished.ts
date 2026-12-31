/*
 * An automation that runs once is finished once its time has come: a state of
 * its own, which nothing starts until it is given another time.
 */
export const statements: ReadonlyArray<string> = ["INSERT INTO vocab_automation_state (word) VALUES ('finished')"]
