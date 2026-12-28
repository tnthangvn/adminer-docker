const segment = (name: string) => encodeURIComponent(name).replaceAll(".", "%2E");

export const databasesPath = (connectionId: string) => `/c/${segment(connectionId)}`;

export type DatabasesState = { createsDatabase?: boolean } | null;

export const databasePath = (connectionId: string, database: string) =>
  `${databasesPath(connectionId)}/${segment(database)}`;

export const tablesPath = (connectionId: string, database: string, schema: string) =>
  `${databasePath(connectionId, database)}/${segment(schema)}`;

export const serverSqlPath = (connectionId: string, database?: string) =>
  `/sql/${segment(connectionId)}${database === undefined ? "" : `?database=${encodeURIComponent(database)}`}`;

export type SchemaAddress = { connectionId: string; database: string; schema: string };
export type TableAddress = SchemaAddress & { table: string };

export const SCHEMA_PAGES = ["schema", "sql", "import", "export"] as const;
export type SchemaPageName = (typeof SCHEMA_PAGES)[number];

export const schemaPagePath = ({ connectionId, database, schema }: SchemaAddress, page: SchemaPageName) =>
  `${tablesPath(connectionId, database, schema)}/${page}`;

export const schemaPath = (connectionId: string, database: string, schema: string) =>
  schemaPagePath({ connectionId, database, schema }, "schema");

const tableRoot = ({ connectionId, database, schema, table }: TableAddress) =>
  `${tablesPath(connectionId, database, schema)}/${segment(table)}`;

export const tablePath = (address: TableAddress) =>
  SCHEMA_PAGES.some((page) => page === address.table) ? `${tableRoot(address)}/data` : tableRoot(address);

const redisRoot = (connectionId: string) => `/r/${segment(connectionId)}`;

export const redisDatabasesPath = redisRoot;

export const redisKeysPath = (connectionId: string, database: number | string) =>
  `${redisRoot(connectionId)}/${database}`;

export const redisCommandPath = (connectionId: string, database: number | string) =>
  `${redisKeysPath(connectionId, database)}/command`;

export const structurePath = (address: TableAddress) => `${tableRoot(address)}/structure`;

export const alterTablePath = (address: TableAddress) => `${tableRoot(address)}/alter`;

export const newTablePath = ({ connectionId, database, schema }: SchemaAddress) =>
  `${tablesPath(connectionId, database, schema)}/new/table`;
