export function createDirectoryDropHandler({ resolveDirectory, onDirectory, onError, onHover }) {
  let latestDrop = 0;
  return async (event) => {
    if (event.type === "enter" || event.type === "over") {
      onHover(true);
      return;
    }
    onHover(false);
    if (event.type !== "drop") return;

    const dropId = ++latestDrop;
    try {
      const directory = await resolveDirectory(event.paths || []);
      // Validation can finish out of order when paths are on slow/network drives.
      if (dropId === latestDrop) await onDirectory(directory);
    } catch (error) {
      if (dropId === latestDrop) onError(error);
    }
  };
}
