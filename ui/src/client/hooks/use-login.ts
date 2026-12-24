import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useRef } from "react";
import { openConnection } from "@/client/api/generated/connection/connection";
import type {
  Connection,
  ConnectionInput,
  ConnectProfile,
  HostKey,
  Profile,
  ProfileInput,
  RevealSecretField,
} from "@/client/api/generated/model";
import {
  connectProfile,
  createProfile,
  revealProfileSecret,
  updateProfile,
} from "@/client/api/generated/profile/profile";
import { trustSshHost } from "@/client/api/generated/ssh/ssh";
import { errorCodeOf } from "@/client/api/error-code";
import type { ApiError } from "@/client/api/request";
import { cacheProfile } from "@/client/profiles";

export type Login = {
  profileId?: string;
  secrets?: ConnectProfile;
  connection?: ConnectionInput;
  save?: ProfileInput;
  saveAfter?: ProfileInput;
  keepSecrets?: RevealSecretField[];
};

type LoginOptions = {
  onSaved?: (profile: Profile) => void;
  onConnected: (connection: Connection, login: Login) => void;
  onFailed?: (error: ApiError) => void;
};

export function useLogin({ onSaved, onConnected, onFailed }: LoginOptions) {
  const queryClient = useQueryClient();
  const resumeFrom = useRef<Login>({});

  const run = async ({ trust, ...login }: Login & { trust?: HostKey }) => {
    resumeFrom.current = login;
    if (trust) {
      try {
        await trustSshHost({ host: trust.host, port: trust.port, fingerprint: trust.fingerprint });
      } catch (failure) {
        if (errorCodeOf(failure as ApiError) !== "SSH.HOST_NOT_OFFERED") throw failure;
      }
    }

    const { keepSecrets = [], save, saveAfter, connection } = login;
    let { profileId } = login;
    const secrets = { ...login.secrets };
    if (profileId) {
      for (const field of keepSecrets) secrets[field] = (await revealProfileSecret(profileId, { field })).value;
    }
    if (save) {
      const profile = profileId ? await updateProfile(profileId, save) : await createProfile(save);
      profileId = profile.id;
      resumeFrom.current = { profileId, secrets };
      cacheProfile(queryClient, profile);
      onSaved?.(profile);
    }
    if (profileId) {
      const connected = await connectProfile(profileId, secrets);
      if (saveAfter) await updateProfile(profileId, saveAfter).catch(() => undefined);
      return connected;
    }
    if (!connection) throw new Error("Nothing to connect to");
    return openConnection(connection);
  };

  const { mutate, reset, isPending, error } = useMutation<Connection, ApiError, Login & { trust?: HostKey }>({
    mutationFn: run,
    gcTime: 0,
    onSuccess: (connection, login) => onConnected(connection, login),
    onError: (failure) => onFailed?.(failure),
  });

  const unknownHost = error && errorCodeOf(error) === "SSH.HOST_UNKNOWN" ? error.info?.error?.hostKey : undefined;

  return {
    isPending,
    error: unknownHost ? null : error,
    unknownHost: unknownHost ?? undefined,
    logIn: (login: Login) => mutate(login),
    trustHost: () => mutate({ ...resumeFrom.current, trust: unknownHost ?? undefined }),
    reset,
  };
}
