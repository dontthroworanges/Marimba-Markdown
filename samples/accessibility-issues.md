## Accessibility checker sample

This page has one example of each problem that Review › Check Accessibility finds. Open the Accessibility tab in the Document Editor to see them listed. It has no Heading 1 and no title property, so the "No document title" tip shows too.

### Links

Unclear link text (warning): for the onboarding steps, [click here](https://contoso.com/onboarding).

Link text that is a web address (tip): see [https://contoso.com/policies/remote-work](https://contoso.com/policies/remote-work).

A clear link, which is not flagged: read the [remote work policy](https://contoso.com/policies/remote-work).

### Pictures

A picture with no alt text (error):

:::image type="content" source="https://learn.microsoft.com/en-us/media/logos/logo-ms-social.png" alt-text="":::

A picture whose alt text is a file name (warning):

:::image type="content" source="https://learn.microsoft.com/en-us/media/logos/logo-ms-social.png" alt-text="IMG_0042.png":::

A picture written inline with no alt text (error): ![](https://learn.microsoft.com/en-us/media/logos/logo-ms-social.png)

A picture with good alt text, which is not flagged:

:::image type="content" source="https://learn.microsoft.com/en-us/media/logos/logo-ms-social.png" alt-text="Microsoft logo.":::

### Headings

The next heading skips from Heading 3 to Heading 5 (warning).

##### A skipped level

The heading after this paragraph is empty (warning).

###

### Tables

A table whose header row is blank (error):

|  |  |
| --- | --- |
| Laptop | Issued on day one |
| Badge | Collect from reception |

A table with one column that has no header (warning):

| Item |  | Owner |
| --- | --- | --- |
| Laptop | Issued on day one | IT |

A table with a header row, which is not flagged:

| Item | When |
| --- | --- |
| Laptop | Issued on day one |

### Text theme colors

The contrast check (error) looks at the active text theme, not the page. To see it, choose a theme in Home › Styles whose paragraph or heading color is light, such as #999999, then select Check again.

```mermaid
flowchart TD
    accTitle: A new flowchart
    A([Start]) --> B[First step]
    B --> C([End])
```
