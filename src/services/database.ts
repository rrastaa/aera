import { invoke } from "@tauri-apps/api/core";

export interface DatabaseStatus {
  sqlite_version: string;
  migration_version: number;
}

export async function getDatabaseStatus(): Promise<DatabaseStatus> {
  return await invoke<DatabaseStatus>("get_database_status");
}