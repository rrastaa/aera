import { invoke } from "@tauri-apps/api/core";

export type AIProvider = "tokenmurah" | "openai" | "gemini" | "custom";

export function detectProviderFromApiKey(apiKey: string): AIProvider | null {
  const trimmed = apiKey.trim();
  if (!trimmed) return null;
  if (trimmed.startsWith("AIza")) {
    return "gemini";
  }
  if (trimmed.startsWith("sk-tm-") || trimmed.startsWith("tm-")) {
    return "tokenmurah";
  }
  if (trimmed.startsWith("sk-")) {
    return "openai";
  }
  return null;
}

export interface ProviderCredentialStatus {
  provider: AIProvider;
  configured: boolean;
  verified?: boolean | null;
}

export interface ProviderVariant {
  id: string;
  provider_id: AIProvider;
  name: string;
  description: string | null;
  base_url: string | null;
  enabled: boolean;
  configured: boolean;
  verified: boolean;
  created_at: string;
  updated_at: string;
}

export interface ProviderVariantStatus {
  variant_id: string;
  provider_id: AIProvider;
  name: string;
  enabled: boolean;
  configured: boolean;
  verified: boolean;
}

export interface VariantRoutingImpact {
  mode: string;
  role: string;
}

export interface CredentialStorageSecurityInfo {
  backend: string;
  native_keychain_active: boolean;
  encryption: string;
  security_note: string;
}

export async function listProviderVariants(): Promise<ProviderVariant[]> {
  return await invoke<ProviderVariant[]>("list_provider_variants");
}

export async function createProviderVariant(params: {
  providerId: AIProvider;
  name: string;
  description?: string | null;
  baseUrl?: string | null;
  apiKey: string;
  enabled?: boolean;
}): Promise<ProviderVariant> {
  return await invoke<ProviderVariant>("create_provider_variant", {
    providerId: params.providerId,
    name: params.name,
    description: params.description ?? null,
    baseUrl: params.baseUrl ?? null,
    apiKey: params.apiKey,
    enabled: params.enabled ?? true,
  });
}

export async function updateProviderVariant(params: {
  variantId: string;
  name: string;
  description?: string | null;
  baseUrl?: string | null;
  apiKey?: string | null;
}): Promise<ProviderVariant> {
  return await invoke<ProviderVariant>("update_provider_variant", {
    variantId: params.variantId,
    name: params.name,
    description: params.description ?? null,
    baseUrl: params.baseUrl ?? null,
    apiKey: params.apiKey ?? null,
  });
}

export async function setProviderVariantEnabled(
  variantId: string,
  enabled: boolean,
): Promise<ProviderVariant> {
  return await invoke<ProviderVariant>("set_provider_variant_enabled", {
    variantId,
    enabled,
  });
}

export async function inspectProviderVariantImpact(
  variantId: string,
): Promise<VariantRoutingImpact[]> {
  return await invoke<VariantRoutingImpact[]>(
    "inspect_provider_variant_impact",
    { variantId },
  );
}

export async function deleteProviderVariant(
  variantId: string,
  clearRoutingReferences = false,
): Promise<void> {
  await invoke("delete_provider_variant", {
    variantId,
    clearRoutingReferences,
  });
}

export async function saveProviderVariantCredential(
  variantId: string,
  apiKey: string,
): Promise<ProviderVariant> {
  return await invoke<ProviderVariant>("save_provider_variant_credential", {
    variantId,
    apiKey,
  });
}

export async function deleteProviderVariantCredential(
  variantId: string,
): Promise<ProviderVariant> {
  return await invoke<ProviderVariant>("delete_provider_variant_credential", {
    variantId,
  });
}

export async function listProviderVariantStatuses(): Promise<
  ProviderVariantStatus[]
> {
  return await invoke<ProviderVariantStatus[]>(
    "list_provider_variant_statuses",
  );
}

export async function getCredentialStorageSecurityInfo(): Promise<CredentialStorageSecurityInfo> {
  return await invoke<CredentialStorageSecurityInfo>(
    "get_credential_storage_security_info",
  );
}

export async function saveApiKey(
  provider: AIProvider,
  apiKey: string,
): Promise<void> {
  await invoke("save_api_key", {
    provider,
    apiKey,
  });
}

export async function hasApiKey(provider: AIProvider): Promise<boolean> {
  return await invoke<boolean>("has_api_key", {
    provider,
  });
}

export async function deleteApiKey(provider: AIProvider): Promise<void> {
  await invoke("delete_api_key", {
    provider,
  });
}

export async function listProviderCredentialStatuses(): Promise<
  ProviderCredentialStatus[]
> {
  return await invoke<ProviderCredentialStatus[]>(
    "list_provider_credential_statuses",
  );
}
