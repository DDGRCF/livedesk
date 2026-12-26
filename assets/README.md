# 花影游塘 · 场景资源

本目录保存五张原创手绘风格素材，均由内置图像生成工具生成，生成提示词见下方。Pictures 中的参考图没有打包进项目。

| 文件 | 用途 |
| --- | --- |
| [pond/bank.png](pond/bank.png) | 1672 × 941 的花岸和池塘底图。岸线位于画面高度约 58.5% 处，宽屏等比裁剪时以岸线为锚点 |
| [pond/atlas.png](pond/atlas.png) | 1536 × 1024 的透明图集。上排为两种垂枝和浮叶，下排只使用睡莲，保留原来的水鸟草图 |
| [pond/swimmers.png](pond/swimmers.png) | 1254 × 1254，从成鸭和幼鸭的侧面原画取背羽、头颈、眼纹和喙的纹理 |
| [pond/flight.png](pond/flight.png) | 1254 × 1254，从成鸭展翼图取覆羽和初级飞羽的纹理 |
| [pond/young.png](pond/young.png) | 1536 × 1024，幼鸭拍翼的美术参考，运行时不加载 |

[加载器](../src/renderer/pond.rs)在编译时嵌入 PNG，启动时生成图集的缩小层级并上传，随后释放 CPU 像素缓冲。替换图集时需同步核对[着色器](../src/renderer/shaders/pond.wgsl)中各个部件的采样矩形、旋转中心和命中范围。树干和分枝由关节位置生成几何体，枝梢挂接图集中的独立花簇。[水鸟网格](../src/renderer/waterfowl/mesh.rs)按原画的像素坐标取色，替换羽毛素材时需要同步调整网格的纹理坐标。[水鸟骨架](../src/renderer/waterfowl/rig.rs)连续计算各关节的位置和方向。[蒙皮着色器](../src/renderer/shaders/feathers.wgsl)用关节矩阵驱动网格，[水面着色器](../src/renderer/shaders/ducks.wgsl)复用当帧投影绘制倒影。锦鲤、鱼食、花苞、露珠、波纹和落花由程序绘制。

`scene_flower_hill/` 保留旧版花坡原画和部件，当前渲染器不加载它们。

<details>
<summary>底图生成提示词</summary>

Use case: illustration-story. Production full bleed 16:9 landscape wallpaper background plate, 2560x1440. Original hand painted gouache impressionist animation background, a shady pond below a massive cascade of blooming magenta pink azaleas in a hidden old garden. No sky, no horizon. Straight frontal view across the water. TOP half fills the entire width with lush vibrant cerise and rose-pink flowering shrubs cascading from above the frame, a few rope-like dark hanging roots, winding trunks, loose irregular clusters of luminous blossoms with dark gaps, deep blue green leaves. Particularly dense at the upper right. Beneath this canopy a narrow shadowed bank of moss covered old dark boulders. Middle left a small wedge of grassy bank in brilliant dappled lime sunlight carpeted with pink petals. The bank ends at a level waterline at 57% of image height. BOTTOM 43% is OPEN WATER, tranquil dark jade pond with beautifully broken painterly reflections of the hot pink flowers, a few tiny floating pink petals, restrained short horizontal glints in shadow. Keep water in lower center and lower right restful, dark and uncluttered for animated subjects to be added later. Strong bold groups of lights and darks. Delightfully tactile visible opaque drybrush strokes, vivid finely observed sunlight, lost and found edges, painterly color blocking, sophisticated gestural brushwork, warm afternoon, idyllic, enchanting. No foreground elements framing bottom. Absolutely NO animals, birds, people, lotus, lily pads, buildings, paths, bridges, waterfalls, sun, typography, watermark, UI or border. No photographic or 3D look, no blur.

</details>

<details>
<summary>透明图集生成提示词</summary>

Use case: illustration-story. Create a production transparent sprite atlas for a garden pond desktop scene. Landscape 3:2 canvas divided into exactly 3 columns and 2 rows of identical SQUARE cells. Exactly 6 fully isolated elements on transparent background, nothing touching the edges of its own square, all centered, fill most of each cell with margin. NO visible grid, labels, outlines, shadows, water or ground. A masterfully hand painted impressionistic gouache animation background style with luminous sunlight coming from upper left, rich natural darks and gestural textured painterly dabs, crisp silhouettes. TOP LEFT CELL: a single trailing branch of vivid magenta pink azaleas hanging vertically down from a short dark woody stem at top center, crowded with many brilliant little pink flowers and deep forest green leaves. TOP MIDDLE: a separate looser cascading twig of pink azaleas, small bright pink flower clusters and long dangling green foliage hanging vertically down from the top center. TOP RIGHT: one single round broad green water lily pad leaf with a notch seen in perspective as a horizontal ellipse from a low angle, no flower. BOTTOM LEFT: one swimming white domestic duck in profile facing RIGHT, with a warm orange bill, detailed white feathers with lavender shadows, no legs or feet visible, flat waterline along underside of belly, only the duck itself. BOTTOM MIDDLE: one cute tiny fluffy yellow duckling in swimming pose looking to the RIGHT side profile, no feet or legs, no water. BOTTOM RIGHT: one single fully opened pale pink water lily flower with golden stamens, side view, JUST the blossom, no leaf or stem. Keep all six assets absolutely separate in their cells. Pure transparency.

</details>

<details>
<summary>游水、觅食和警觉生成提示词</summary>

Use case: hand-painted wildlife animation production artwork. A precise transparent sprite sheet of 16 isolated duck poses, square canvas divided into EXACTLY FOUR equal columns by FOUR equal rows. Invisible grid. One bird centered inside each square cell with generous clear space around it. No shadows or water. Every bird is swimming, afloat, horizontal waterline at belly, NO legs and feet visible. Art direction: accurate natural history field guide meets impressionist oil and gouache, detailed directional small brushstrokes, natural feather edges, ambient violet in shadows, warm directional light from upper left. Real anatomy. No cartoon, no smiling eyes, no rubber ducks, no 3D toy shapes, no thick outlines, no text, no watermark. Each adult is the same graceful slender white domestic mallard duck, pearl white plumage with warm ivory layered flight feathers, blue-grey shaded edges, slim gently curving neck, swept pointed tail, low elongated floating body, naturally small dark eye, long flat dull orange bill with nostril. Camera low, slightly above water. All 16 are complete and fully separate on transparent background.
ROW 1: four different views of the SAME WHITE ADULT. 1 swimming to the RIGHT strict side profile relaxed. 2 three-quarter view turning towards viewer and right. 3 directly FRONT facing viewer. 4 three-quarter BACK swimming away to the right.
ROW 2: same adult white duck. 1 straight BACK view looking away. 2 right profile with neck reaching forward to look down. 3 right profile with bill dipped down all the way to the water surface to feed. 4 right profile with head high alert neck raised.
ROW 3: same four views as row 1 but of a young wild mallard duckling, warm ochre-yellow down with chocolate brown crown, dark eye stripe, mottled dark brown back and small dark bill: right profile, towards and right, front, away and right.
ROW 4: same four poses as row 2 but of the same realistic wild mallard duckling: direct back, looking down right, feeding right, head high right.
Exactly 4x4. No reflections, splashes, or background.

</details>

<details>
<summary>成鸭展翅生成提示词</summary>

Hand painted natural history illustration for a production animation sprite sheet. Transparent background, square canvas, EXACTLY THREE rows by THREE columns, invisible grid, nine equally spaced independent illustrations. A single adult white domestic mallard duck flying to the RIGHT in strict side profile in each equal square. Keep wings, bill, feet all completely inside its own cell and not touching edges. Same anatomy in all frames. Slim slightly curved neck extended forward, small natural dark eye, orange flat straight bill, lean pearl-white feathered body with orange webbed feet trailing, real anatomy of a wild duck. Strong elegant tapered long wing shapes with individually visible separated primary feathers. Gouache painterly brushwork and subtle warmth in highlights, lavender-gray cool feather shadows. Adult sophisticated artistic style, no cartoon, no toy, no 3D, no text, no labels, no border, NO water or ground or shadow. Consistent rightward horizontal flight. These are sequential beats of wings in flight.
TOP ROW 1. taking off, wings lifting halfway upward, legs pushing back. 2. wings raised high over back, broad fan of primary feathers. 3. wings sweeping forward and up, slightly lower.
MIDDLE ROW 4. wings extended straight OUT almost horizontal and foreshortened. 5. Wings swept DOWN halfway, underside of feathers visible. 6. Wings fully lowered pointing DOWN below the belly.
BOTTOM ROW 7. wings down and flexed, wrists tucked for upstroke. 8. wings out to sides slightly curved up, tips pointing DOWN. 9. wings halfway up, elbows high, tips trailing. Every bird has a different natural wing position. No other elements.

</details>

<details>
<summary>幼鸭展翅生成提示词</summary>

Hand painted natural history illustration for a wildlife animation on a transparent background. One exact sprite atlas, 3 columns by 2 rows in a wide 3:2 canvas. Six isolated poses of the SAME small, young, feathered juvenile wild mallard in right-facing side view, in a startled jump in flight. Rich yellow buff face with dark stripe across the eye, dark chestnut crown, small dark beak, buff yellow belly, dark brown back with pale ochre spots, soft brown feathered wings, tiny dark webbed feet trailing behind. Realistic anatomy and small natural eyes. Natural daylight, hand-painted gouache brushwork, naturalistic detail. Each complete illustration must fit inside one cell of the invisible 3 by 2 grid, centered, generous transparent margins. First row: wing tips high over the back, wing tips raised diagonally, wings extended horizontally. Second row: wings angled down, both wings lowered BELOW belly, wings partly folded and lifting up. Every bird is identical in color and faces to the right. No backgrounds, no shadows, no water, no text, no outlines, no labels or lines, no toy or cartoon.

</details>

<details>
<summary>幼鸭展翅透明背景修订生成提示词</summary>

Remove all of the white paper background and shadows surrounding these six isolated mallard young duck flight poses. Export transparent PNG, preserving the exact 3x2 layout, colors, details, and spacing. Fully transparent alpha=0 everywhere between the subjects. Preserve these six wing positions without any other changes.

</details>
