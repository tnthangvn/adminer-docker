import { createContext, useContext } from "react";

type PasswordNeeded = { connectionId: string | null; clear: () => void };

export const PasswordNeededContext = createContext<PasswordNeeded>({ connectionId: null, clear: () => {} });

export const usePasswordNeeded = () => useContext(PasswordNeededContext);
