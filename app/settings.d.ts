type Notifications = { notifyAsk: boolean; notifyDone: boolean };
export function openSettings(
  call: (change?: {
    field: keyof Notifications;
    value: boolean;
  }) => Promise<Notifications>,
  language: string,
): Promise<void>;
type Destination = { owner: string };
export function ownerOptions(
  current: string,
  destinations?: Destination[],
): string[];
export function openWebhooks(
  call: (body: object) => Promise<unknown>,
  language: string,
  owner: string,
  onChange?: (destinations: Destination[]) => void,
): void;
