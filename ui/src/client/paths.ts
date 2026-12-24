const segment = (name: string) => encodeURIComponent(name).replaceAll(".", "%2E");

export const databasesPath = (connectionId: string) => `/c/${segment(connectionId)}`;

export const databasePath = (connectionId: string, database: string) =>
  `${databasesPath(connectionId)}/${segment(database)}`;

export const tablesPath = (connectionId: string, database: string, schema: string) =>
  `${databasePath(connectionId, database)}/${segment(schema)}`;
