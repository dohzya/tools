import * as childProcess from "node:child_process";
import * as path from "node:path";
import * as vscode from "vscode";
import * as critique from "./critique";

const REFERENCE_MAP_FILE = "reference-map.json";

/**
 * `reference-map.json` path, in the state directory the CLI would use from
 * the workspace: the `dzMdReview.stateDir` setting, else `CRITIQUE_STATE_DIR`
 * (as the extension host received it), else the default.
 */
export function referenceMapFile(): string {
  return path.join(resolveStateDir(resolveCwd()), REFERENCE_MAP_FILE);
}

/**
 * `file` (absolute) as the reference map names it, like the CLI: relative to
 * the Git root of the workspace, else to the folder holding the state
 * directory. `undefined` for a file outside that root.
 */
export function referenceMapPath(file: string): string | undefined {
  const cwd = resolveCwd();
  const root = findGitRoot(cwd) ?? path.dirname(resolveStateDir(cwd));
  const relative = path.relative(root, file);
  return relative === "" || relative.startsWith("..") ||
      path.isAbsolute(relative)
    ? undefined
    : relative.split(path.sep).join("/");
}

/**
 * File the target `targetPath` of a ref in `documentPath` designates, as the
 * CLI run from the workspace resolves it (bare paths against its Git root).
 */
export function referenceTargetFile(
  documentPath: string,
  targetPath: string,
): string {
  const cwd = resolveCwd();
  return critique.referenceTargetFile(
    cwd,
    documentPath,
    targetPath,
    findGitRoot(cwd),
  );
}

function resolveStateDir(cwd: string): string {
  const setting = vscode.workspace.getConfiguration("dzMdReview").get<string>(
    "stateDir",
  );
  const dir = critique.stateDir(findGitRoot(cwd) ?? cwd, [
    typeof setting === "string" ? setting : "",
    process.env.CRITIQUE_STATE_DIR ?? "",
  ]);
  // The CLI resolves a relative directory against its cwd.
  return path.resolve(cwd, dir);
}

function findGitRoot(cwd: string): string | undefined {
  const result = childProcess.spawnSync(
    "git",
    ["rev-parse", "--show-toplevel"],
    { cwd, encoding: "utf8" },
  );
  const root = result.status === 0 ? result.stdout.trim() : "";
  return root.length > 0 ? root : undefined;
}

function resolveCwd(): string {
  const workspaceRoot = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
  if (workspaceRoot) {
    return workspaceRoot;
  }

  // No open workspace folder (single-file mode): fall back to the active
  // document's own directory, mirroring the assumption
  // `getReviewPanelDocumentPath` already makes elsewhere in this package.
  const documentPath = vscode.window.activeTextEditor?.document.uri.fsPath;
  if (documentPath) {
    return path.dirname(documentPath);
  }

  return process.cwd();
}
