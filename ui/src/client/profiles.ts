import type { QueryClient } from "@tanstack/react-query";
import { getListProfilesQueryKey } from "@/client/api/generated/profile/profile";
import type { Profile } from "@/client/api/generated/model";

const byName = (a: Profile, b: Profile) => a.name.localeCompare(b.name);

export function cacheProfile(queryClient: QueryClient, profile: Profile) {
  queryClient.setQueryData<Profile[]>(getListProfilesQueryKey(), (profiles = []) =>
    [...profiles.filter(({ id }) => id !== profile.id), profile].sort(byName),
  );
}

export function uncacheProfile(queryClient: QueryClient, profileId: string) {
  queryClient.setQueryData<Profile[]>(getListProfilesQueryKey(), (profiles = []) =>
    profiles.filter(({ id }) => id !== profileId),
  );
}

export function connectsWithoutAsking({ savesPasswords, hasSshSecret, isOpen, ssh }: Profile): boolean {
  return isOpen || (savesPasswords && (ssh?.method !== "password" || hasSshSecret));
}
