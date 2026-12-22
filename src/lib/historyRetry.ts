// Recognition errors propagate. A clipboard failure leaves a saved result.
export async function retryAndCopy(
  id: string,
  retry: (id: string) => Promise<string>,
  copy: (text: string) => Promise<void>
): Promise<boolean> {
  const text = await retry(id);
  try {
    await copy(text);
    return true;
  } catch {
    return false;
  }
}
