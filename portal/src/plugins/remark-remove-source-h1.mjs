/**
 * Remove the source Markdown H1 when it duplicates the frontmatter title
 * rendered by Starlight's PageTitle component.
 */
function normalize(text) {
  return String(text || '')
    .replace(/[‘’]/g, "'")
    .replace(/[“”]/g, '"')
    .replace(/\s+/g, ' ')
    .trim();
}

function headingText(node) {
  return (node.children ?? [])
    .flatMap((child) => (child.children ? [headingText(child)] : [child.value ?? '']))
    .join('')
    .trim();
}

export default function removeSourceH1() {
  return function transform(tree, file) {
    const title = file?.data?.astro?.frontmatter?.title;
    if (title === undefined) return;

    const firstH1Index = tree.children.findIndex(
      (node) => node.type === 'heading' && node.depth === 1,
    );
    if (firstH1Index === -1) return;

    if (normalize(headingText(tree.children[firstH1Index])) === normalize(title)) {
      tree.children.splice(firstH1Index, 1);
    }
  };
}
