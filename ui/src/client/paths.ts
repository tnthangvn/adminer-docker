const segment = (name: string) => encodeURIComponent(name).replaceAll(".", "%2E");

export const databasesPath = (connectionId: string) => `/c/${segment(connectionId)}`;

export const databasePath = (connectionId: string, database: string) =>
  `${databasesPath(connectionId)}/${segment(database)}`;

export const tablesPath = (connectionId: string, database: string, schema: string) =>
  `${databasePath(connectionId, database)}/${segment(schema)}`;

export type TableAddress = { connectionId: string; database: string; schema: string; table: string };

const SCHEMA_PAGE = "schema";

export const schemaPath = (connectionId: string, database: string, schema: string) =>
  `${tablesPath(connectionId, database, schema)}/${SCHEMA_PAGE}`;

const tableRoot = ({ connectionId, database, schema, table }: TableAddress) =>
  `${tablesPath(connectionId, database, schema)}/${segment(table)}`;

export const tablePath = (address: TableAddress) =>
  address.table === SCHEMA_PAGE ? `${tableRoot(address)}/data` : tableRoot(address);

export const structurePath = (address: TableAddress) => `${tableRoot(address)}/structure`;
