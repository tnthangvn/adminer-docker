import { createContext, useContext } from "react";

export type AppVersionState = { version?: string; isOutdated: boolean };

export const AppVersionContext = createContext<AppVersionState>({ isOutdated: false });

export const useAppVersion = () => useContext(AppVersionContext);
