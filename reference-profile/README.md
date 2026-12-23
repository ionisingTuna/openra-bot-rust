# Reference profile

These small greyscale crops were captured from OpenRA Red Alert release-20250330, English, UI scale 1, at a 1280 × 720 client resolution. They are examples for the bundled opener. Use your own crops for different display settings, team colours, or terrain.

| Target | Regular filename | Also capture its `READY` state? |
| --- | --- | --- |
| MCV before deployment | `mcv.png` | No |
| Construction yard after deployment | `deployed_mcv_grass_1.png` | No |
| Power plant | `power_plant_menu.png` | Yes |
| Barracks | `allied_barracks_menu_1.png` | Yes |
| Ore refinery | `ore_menu_1.png` | Yes |
| War factory | `war_factory_menu_1.png` | Yes |
| Service depot | `service_depot_menu_1.png` | Yes |
| Vehicle tab | `tank_context_menu.png` | No |
| Light tank | `light_tank_menu_1.png` | No |

For example, pair `power_plant_menu.png` with `ready-power_plant_menu.png`. Take idle and ready crops from the same icon position, without a tooltip or cursor covering it. The idle crop can be the full icon; the ready crop should include the label text and be centred on the icon. New numbered variants can use the names listed in `Target::templates` in [`build_order.rs`](../build_order.rs).

The `capture`, `crop` and `match` commands can prepare and check these files before `run` sends any input.
