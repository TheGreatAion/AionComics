// Where the end-to-end tests keep their scratch files, and the test copy they talk to.
import { tmpdir } from "node:os";
import { join } from "node:path";

/** The work folder: the scratch comics folder, the books to add, test homes and screenshots. */
export const WORK = (process.env.AION_E2E_DIR ?? join(tmpdir(), "aion-e2e")).replaceAll("\\", "/").replace(/\/?$/, "/");
/** The debug port the test copy listens on (run.ps1 gives each lane its own). */
export const PORT = Number(process.env.AION_E2E_PORT) || 9333;
/** The test copy's own data folder (AION_TEST_HOME), with forward slashes. */
export const HOME = (process.env.AION_TEST_HOME ?? "").replaceAll("\\", "/");
/** Whether a data folder (as get_settings reports it) is this test copy's: never touch another window. */
export const mine = (dataDir) => !!HOME && dataDir.replaceAll("\\", "/").toLowerCase().startsWith(HOME.toLowerCase());
