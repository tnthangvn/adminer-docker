import { useSyncExternalStore } from "react";
import { isPasswordRequired, onPasswordRequiredChange } from "@/client/password-session";

export const usePasswordRequired = () => useSyncExternalStore(onPasswordRequiredChange, isPasswordRequired);
