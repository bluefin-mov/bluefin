export function publicVideoOnSelection(item) {
  return !!item && !item.hasChildren && ['movie','episode','musicVideo','video'].includes(item.kind)
    && Array.isArray(item.permittedActions) && item.permittedActions.includes('play');
}

export async function selectPublicItem(client, item, play, details) {
  if (!client.visible(item)) throw Error('This title is no longer available.');
  return publicVideoOnSelection(item) ? play(item) : details(item);
}
