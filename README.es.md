<div align="center">

[English](README.md) | [Türkçe](README.tr.md) | [Français](README.fr.md) | **Español** | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md)

# CptnTrainer

**Un trainer dentro del juego, autónomo, para Windows.**

Inyecta, pulsa `F4`, `INSERT` o `RB + A` en un mando y controla el juego desde un menú completo dentro del juego.

![Platform](https://img.shields.io/badge/platform-Windows-0078D6?style=flat-square&logo=windows&logoColor=white)
![Stars](https://img.shields.io/github/stars/CptnMathh/CptnTrainer?style=flat-square)
![Issues](https://img.shields.io/github/issues/CptnMathh/CptnTrainer?style=flat-square)

Si este proyecto te sirve, considera dejar una estrella. Mantiene el trabajo en marcha.

Discord : [https://discord.gg/YJQW9bHbxh](https://discord.gg/3skm5dxXZq)

# DEMO

**[▶ Ver el trainer en la demo interactiva en línea](https://cptnmathh.github.io/CptnTrainer/)**

Puedes previsualizar todo el menú aquí; perdón, no da dinero en la vida real... WIP

</div>

# EL PROYECTO AHORA ES DE CÓDIGO ABIERTO, ¡HAGÁMOSLO JUNTOS!
> [!WARNING]
> Para toda merge request, ten en cuenta:
> Optimizado, seguro frente a cierres, funcionando en todos los ports, la navegación del menú sigue organizada y manteniendo esta lógica: lo útil primero, lo inútil debajo (no olvides la etiqueta [WIP] si hace falta, traduce para todos los idiomas).
> Explica qué hay en tu merge request y cómo — me resulta más fácil entender rápido lo que hiciste.
---

## Índice

- [Visión general](#visión-general)
- [Uso](#uso)
- [Soporte de mandos](#soporte-de-mandos)
- [Características](#características)
  - [Menú](#menú)
  - [Jugador](#jugador)
  - [NPC](#npc)
  - [Armas](#armas)
  - [Vehículos](#vehículos)
  - [Teletransporte](#teletransporte)
  - [Mundo](#mundo)
  - [Paneles superpuestos](#paneles-superpuestos)
  - [Inyector](#inyector)
- [Estado](#estado)
- [Comentarios](#comentarios)

---

## Visión general

CptnTrainer es un inyector autónomo — un único `.exe` (unos 110 MB) que lleva el trainer dentro, lo carga en un juego en ejecución y abre un menú completo directamente dentro del juego.

- Ningún archivo del juego que modificar.
- La carpeta del juego no se toca.
- No se requiere instalación tradicional.
- Ajustes, posiciones guardadas y logs almacenados aparte.
- Menú completo en **inglés, francés, español, turco, chino simplificado y chino tradicional**.

---

## Uso

0. Pon `CptnTrainer-Injector.exe` donde quieras — es el único archivo necesario (unos 110 MB: el trainer va integrado, no hay una `.dll` aparte que descargar ni mantener al lado). Si una `CptnTrainer.dll` antigua está junto a él, bórrala: una `.dll` junto al exe tiene prioridad sobre el trainer integrado.
1. Ejecuta `CptnTrainer-Injector.exe`.
2. Selecciona el proceso del juego en ejecución con las flechas.
3. Pulsa `Enter` para inyectar el trainer.
4. Abre el menú dentro del juego:

| Dispositivo | Entrada |
|---|---|
| Teclado | `F4` o `Insert` |
| Mando | `RB + A` |

> [!NOTE]
> Todos los archivos escritos por el trainer (ajustes, posiciones guardadas, logs) se almacenan en:
>
> `%LOCALAPPDATA%\victory\CptnTrainer\`
>
> Los ajustes viven en `CptnTrainer-Setting.toml` — un archivo TOML estructurado, editable a mano, con valores tipados y secciones. Las escrituras son atómicas (un cierre en mitad del guardado jamás puede truncarlo), un archivo corrupto se aparta como copia de seguridad en lugar de perderse, y los archivos planos `clave=valor` de versiones antiguas migran automáticamente en el primer arranque — nada se pierde.

---

## Soporte de mandos

**Automático** (por defecto): la primera entrada decide. Un mando XInput — mandos de Xbox y cualquier cosa que emule uno (Steam Input, DS4Windows) — mantiene el juego en XInput; un mando que XInput no puede ver — PlayStation **DualSense**, DualShock 4, Switch Pro, por Bluetooth o USB, **sin necesidad de Steam Input ni DS4Windows** — se detecta en su primer toque y el cambio de backend se recuerda entre sesiones. Los jugadores de teclado y ratón nunca pagan el coste de la detección: mientras ningún mando responde, queda en reposo a un escaneo por segundo.

`Ajustes → Entrada de mando` siempre puede forzar un backend, en vivo, sin reinyección:

| Opción | Qué hace |
|---|---|
| **Automático** | La detección anterior. |
| **Mando DualSens** | Ambos backends fusionados: los mandos XInput conservan su mapeo XInput correcto, los demás mandos HID responden a través de Windows.Gaming.Input. |
| **Mando Xbox** | Solo XInput. |

- Dentro del menú todo funciona con el mando: navegación, `RB + A` para abrir/cerrar, clic del stick derecho para marcar favoritos, desplazamiento con stick y zonas muertas correctas.
- Conectar el mando después de inyectar no es problema — los mandos se redetectan continuamente.

---

## Características

### Menú

Un menú reorganizado en torno a las características más usadas:

**Favoritos → Jugador → Vehículo → NPC → Armas → Teletransporte → Mundo → Clima y hora → Diversión → Varios → Ajustes**

La navegación, como prefieras:

- **Teclado** — flechas, Enter, Retroceso y Suprimir.
- **Mando** — cruceta y A/B, `Y` para favoritos, `RB + A` para abrir/cerrar.
- **Ratón** — soporte completo: pasar por encima, clic, desplazamiento con la rueda, deslizadores. Los clics destinados a tus otras ventanas pasan con normalidad — el trainer nunca atrapa tu cursor.

Herramientas integradas:

- **Búsqueda** — `Ctrl+F` busca cada truco, vehículo, arma y lugar desde cualquier parte.
- **Favoritos** — marca cualquier fila con `F3`, `F`, el `Y` del mando o un clic del botón central: encabeza su página y llega a la página de Favoritos, conservado entre sesiones.
- **Tres diseños** — la lista clásica, el estilo de riel de iconos hecho para el mando, y el panel de PC (columnas, deslizadores, pensado para el ratón).
- **Personalización profunda** — temas de color, tamaño del menú, densidad de filas, opacidad, banner, estilo de interruptores y un deslizador de tamaño de imagen (50–300 %) con vista previa en vivo.
- **Imágenes en alta definición** — vehículos, armas, retratos de NPC y animales renderizados desde fuentes de resolución completa, nítidos incluso en tamaños grandes.
- **Seis idiomas** — todo el menú (páginas, botones, interruptores, textos de ayuda, valores de opciones) en inglés, francés, español, turco, chino simplificado y chino tradicional. Los iconos nunca cambian con el idioma.
- Con el menú abierto, el juego no recibe nada — las entradas de teclado, ratón y mando se filtran todas (el mando se enmascara justo en el punto donde el juego fusiona cada fuente de controladores: XInput, SDL y HID nativo quedan cubiertos por igual) — mientras los clics y teclas destinados a tus otras aplicaciones siguen funcionando.
- **Discord Rich Presence** — muestra el juego en tu estado de Discord: a quién interpretas, a pie o conduciendo qué, la hora dentro del juego. Activado por defecto, un interruptor en Ajustes, necesita la app de Discord en ejecución.
- **Sin coste de entrada** — el filtrado de entradas y los escaneos de hooks están diseñados para cero microtirones: nada pesado corre en la ruta de renderizado, y el ratón nunca se enruta por el trainer mientras juegas.

### Jugador

- **Modo Dios** — evita el daño del jugador.
- **Curación y armadura** — restaura salud y armadura.
- **Invisible** — oculta el modelo del jugador y evita las reacciones de los NPC.
- **Sin ruido** — los NPC ignoran por completo al jugador.
- **Sin ragdoll** — evita los efectos de ragdoll.
- **Resistencia ilimitada**.
- **Nivel de búsqueda** — controla el nivel de búsqueda.
- **Atributos del personaje** — edita los atributos de Lucia y Jason:
  - Salud máxima
  - Resistencia máxima
  - Concentración máxima
  - Valores de 0 a 100, en pasos de 10.
- **Noclip** — muévete libremente por el mundo.
  - Controles de teclado.
  - Soporte de mando: stick izquierdo para el movimiento, stick derecho y gatillos para lo vertical.
- **Super salto** — ajusta la altura del salto desde un escalón hasta un tejado: el salto del juego se intercepta y se impulsa hacia arriba, el aterrizaje se suaviza, y el daño por caída se suprime mientras dura.

#### Figura corporal

Un editor de cuerpo completo para Jason y Lucia, en `Jugador → Personaje y dinero → Figura corporal`:

- **36 controles individuales** en seis páginas de partes del cuerpo — Pecho, Vientre y cintura, Caderas y trasero, Piernas, Brazos y hombros, Espalda y cuello — grasa y músculo por parte, además de formas que las macros no alcanzan (tamaño/altura/separación/redondez del pecho, anchura de caderas, tamaño del trasero, bíceps, tríceps…).
- **Macros de grasa / músculo corporal** — un deslizador mueve juntos todos los controles de su clase; las páginas de partes afinan después. La macro siempre muestra la media honesta de su clase.
- Ajuste en vivo con Izquierda/Derecha, en pasos del 5 % de **-100 % a +150 %** — aplicado sobre la figura propia del personaje, que se captura una vez y se restaura parte a parte cuando un deslizador vuelve a cero.
- **Todo persiste entre sesiones, por personaje** — la figura de Jason y la de Lucia son independientes, escritas en el archivo de ajustes en el momento en que se mueve un deslizador; una reinyección jamás confunde un cuerpo modelado con el natural.
- **Restablecer cuerpo** — todos los deslizadores de ambos personajes de vuelta a cero en una pulsación.
- Solo Jason y Lucia — un modelo intercambiado nunca se modela.

#### Gestión del dinero

- **Efectivo** — el número mostrado es el objetivo; Enter lo sincroniza a través del sistema de recompensas nativo del juego.
- **Bloquear cash y banco** — los valores dejan de moverse: lo que el juego intente añadir o quitar, el número congelado se repone.
- **Saldo bancario** — hasta **$999.999.999**, depositado a través del **propio sistema de transacciones del juego**: nada se escribe a mano en la memoria, así que el dinero es real — puede gastarse, retirarse en el cajero y transferirse al ahorro familiar, y el HUD y el teléfono lo siguen por su cuenta. Enter completa la cuenta hasta el número mostrado; **el saldo aquí solo sube** — bajarlo a mano es exactamente lo que hace que el juego rechace las transacciones bancarias hasta recargar, así que es el propio juego quien lo baja cuando gastas o transfieres. El límite de nivel de la cuenta crece con la historia, y el depósito lo respeta. (Si una versión antigua escribió tu saldo a mano, recarga la partida una vez y la cuenta vuelve a estar limpia.)

### NPC

- **Jugar como NPC** — toma el control de cualquier personaje del catálogo, incluidos Lucia y Jason.
- **Generar NPC** — genera gente del catálogo en el mundo.
- **Intercambio de cuerpo bien hecho** — dejar un cuerpo lo devuelve a ser un peatón ordinario; los dobles de los protagonistas se limpian en lugar de vagar por el mundo como tu copia.
- **Guardar intercambio de cuerpo** — restaura opcionalmente tu cuerpo intercambiado en la siguiente sesión. Apagar el interruptor borra de inmediato todo intercambio guardado. Lucia y Jason mismos nunca se guardan — son los protagonistas del juego, no intercambios reales.
- **Guardaespaldas** — genera, gestiona y despide guardias.
- **Extras divertidos** — modo Cabeza grande y más.
- Retratos de NPC en alta definición en el catálogo.

### Armas

Un sistema completo de gestión de armas que cubre todo el catálogo del juego, organizado en 14 categorías:

| Categoría | Categoría |
|---|---|
| Pistolas | Revólveres |
| Subfusiles | Escopetas |
| Rifles de asalto | Rifles tácticos |
| Francotiradores | Ametralladoras |
| Lanzadores | Explosivos |
| Especial | Cuerpo a cuerpo |
| Deportes | Equipo |

- Los nombres de armas reales del juego.
- Imágenes en alta definición para la mayoría del catálogo.
- Los huecos de armas se vacían antes de conceder un arma nueva para evitar conflictos al reemplazar una existente.
- Opciones de munición.
- **Muertes de un golpe** — todo lo que golpeas muere al instante: el daño elevado por encima de toda reserva de vida, junto al multiplicador de daño más moderado.
- Opciones de daño de armas.
- **Dar todo / Recargar todo / Quitar todo** — acciones de arsenal en masa: todo el catálogo concedido progresivamente, munición rellenada en todo lo que llevas, o el inventario vaciado de una vez.

### Vehículos

#### Generación de vehículos

- Coches
- Motos y bicicletas
- Barcos
- Aeronaves
- Camiones, furgonetas y utilitarios
- Vehículos de emergencia
- Vehículos militares

Los vehículos aparecen a unos 4 metros delante del jugador, en el suelo, para los coches, motos y bicis soportados. Los demás tipos conservan su comportamiento de generación nativo.

- **Calificaciones de rendimiento** — bajo la vista previa del vehículo, las calificaciones sobre 10 de Velocidad / Aceleración / Agarre / Frenado (de los datos de [Palmshift](https://github.com/Piixell/Palmshift) ajustados por la comunidad), mostradas solo para los vehículos que los datos cubren — una calificación desconocida simplemente deja fuera su fila.
- **Special & Standout** — 282 configuraciones únicas de historia, bandas y misiones en cinco categorías: el vehículo aparece con su kit especial, piezas y pintura ya montados.

#### Modificaciones de vehículos

Todo para tu montura en un submenú:

- **Coche indestructible** — la protección todo en uno: mientras está activo, el vehículo se repara continuamente (carrocería, piezas), se limpia (suciedad, calcomanías, humedad), se mantiene con la salud de motor/carrocería/gasolina al completo y se remarca como invencible cada segundo — de verdad se queda como recién salido de fábrica, y se aplica incluso a un vehículo al que entras *después* de activarlo.
- **Quitar rastreador** — quita el rastreador antirrobo del coche en el que estás o junto a ti: es tuyo para quedarlo o venderlo.
- **Desbloquear velocidad punta** — un simple ON/OFF: ON multiplica por diez el límite de velocidad punta — sin límite en la práctica — aplicado continuamente, así que te sigue a cada vehículo nuevo; OFF restaura el límite propio del juego en una pasada.
- **Impulso de velocidad** — multiplicador de aceleración con elección real: Off / x1.5 / x2 / x3 / x5, independiente del límite de velocidad. Combínalos a tu manera: contundente pero limitado, o cohete.
- **Nitro, Cinturón, Combustible infinito, Neumáticos que nunca revientan**.
- **Neumáticos de drift y nivel de drift** — comportamiento de drift arcade con intensidad ajustable, para los vehículos que lo aceptan.
- **Traer el vehículo más cercano** — el vehículo más cercano en 60 m se mueve frente a ti, sobre sus ruedas.
- **Puertas abiertas/cerradas** — si alguna puerta está abierta se cierran todas, si no se abren todas — capó y maletero incluidos.
- **Arrancar las puertas** — todas las puertas arrancadas de una vez.
- **Potencia de frenado** — los frenos muerden más fuerte: Original / x2 / x3 / Instantáneo, la deceleración aplicada cuadro a cuadro.
- **Ingrávido, Sin colisión, Opacidad, Sesgo de dirección** — los toggles de física: un coche flotante, fantasma, transparente, o que tira hacia un lado.
- **Subir tras el spawn** — después de aparecer el vehículo, se te coloca directamente en el asiento del conductor.
- **Invocar último vehículo** — tu último vehículo conducido se teletransporta frente a ti, asentado sobre sus ruedas. **Subir al vehículo más cercano** — directo al asiento del conductor del más cercano en 100 m. **Nivel de suciedad y Bloqueo de puertas** — los controles de cuidado: cuán sucio se ve el coche y si sus puertas permanecen bloqueadas.

### Teletransporte

Listas de coordenadas incluidas, organizadas por categoría:

- Ciudades
- Cartas de colección
- Puntos de WAiNK Scan
- Vehículos únicos
- Tiendas de Vice City
- Easter eggs

Opciones adicionales:

- **10 espacios de posiciones guardadas** — guarda, recarga y renombra tus propios puntos.
- **Deshacer el último teletransporte** — cada teletransporte recuerda dónde estabas; una pulsación te devuelve.
- Teletransporte al waypoint del mapa.
- Teletransporte al objetivo de la misión.
- Salto hacia adelante.
- Seguimiento del progreso de la colección, guardado entre sesiones.

### Mundo

- **ESP** — ve peones y vehículos a través de las paredes, con varios modos y alcances.
- **Limpiar zona** — quita el tráfico, los peatones o todo a tu alrededor.
- Hora del día y velocidad del mundo.
- Control del clima.
- **Cámara lenta con el menú abierto** — estilo rueda de armas: el mundo corre a mitad o cuarto de velocidad, o se pausa, mientras navegas (Inactivo / Mitad / Cuarto / Pausado).
- **Clima completo** — los 166 tipos de clima del juego: los 33 principales más la lista clásica, las variantes de las cuatro estaciones y los climas de misión, cada uno forzado como el juego lo mantiene (sin derivas al minuto). **Lluvia, viento y nieve se controlan independientemente** del tipo — seis niveles de lluvia, seis velocidades de viento, cinco niveles de nieve hasta ventisca — más **relámpagos** a demanda, **Mantener este clima** (una misión que impone su cielo es rechazada), la **congelación** total, y **volver a la normalidad** devolviendo el ciclo al juego.
- **Velocidad del mundo hasta x2 o pausa completa** — el tiempo del mundo, de tortuga a doble, o detenido.
- Desactivar tráfico y peatones.
- **Densidades de tráfico y peatones, en deslizadores** — de calles vacías al doble de la gente habitual, en siete pasos (Nada / x0.25 / x0.5 / x0.75 / Normal / x1.5 / x2), en vez de solo encendido y apagado.
- **Congelar tráfico / congelar peatones** — cada vehículo (o peatón) a tu alrededor queda clavado donde está; tu vehículo, sus pasajeros y tus guardaespaldas nunca se congelan, y apagar lo suelta todo.
- **Gravedad ajustable** — Normal, Baja, Muy baja o Nula, para todo el mundo (la gravedad lunar sigue como preset aparte).
- **Nivel del mar** — el propio océano subido o bajado en nueve pasos, de -50 m bajo la tierra a +120 m sobre la ciudad, restaurado exactamente al apagar.
- Gravedad lunar.
- Revelar mapa.
- Opciones de mundo adicionales.

### Taller de tuning

En `Vehículo → Taller de tuning` — el port de la investigación de Kerosene, a través del componente de mods del juego (cada llamada interna verificada byte a byte contra el build 1.0.2.1 y protegida contra excepciones; un build equivocado cierra el taller en vez de adivinar).

- **Cada hueco del coche, cada pieza que el juego lista** — motor, frenos, caja, suspensión, carrocería, ruedas, luces, placas, equipo policial y más, cada pieza por su nombre real (23 298 piezas nombradas desde los archivos del juego), montada **en vivo** con izquierda/derecha como hace el taller: lo que hay sale, lo nuevo entra, y el montaje se verifica un momento después — una pieza que la nativa rechaza se reintenta por la rutina de añadir del juego, así que las piezas de otros kits también entran.
- **Mejora total** — el Stage o Level más alto en cada hueco de rendimiento, con una pulsación. El aspecto no cambia.
- **Vuelta a stock** — todo lo que el taller cambió en el coche vuelve exactamente como estaba.
- **Pintura custom RGB en vivo** — colores primario y secundario en deslizadores rojo/verde/azul, cada cambio emparejado al instante con la más cercana de las ~4.000 pinturas del juego y aplicado; **Restaurar** devuelve la pintura que el coche llevaba antes.

- **Versiones de fábrica** — versiones policía, taxi, guardacostas, militar, lifeguard y especiales: el juego las construye desde presets (una Lowline policial es el modelo base en su kit policial), y el taller las aplica al coche en el que estás — 3.344 presets de fábrica sobre 327 modelos, las de servicio con nombre. El raro preset que dejaría el coche sin carrocería es vigilado y la carrocería se repone.
- **Piezas de este vehículo** — cada pieza de las demás versiones del modelo (barras de luces, defensas, pinturas de servicio…) se une automáticamente a la lista del hueco, montada como cualquier otra pieza.

### Spooner

Desde el menú principal — el port de la creación de objetos de Kyuhl (la investigación Spooner de Kerosene), a través de las tareas de creación async del juego, exactamente como los peds y vehículos ya se crean aquí:

- **4.760 objetos por sus nombres**, en las 19 categorías leídas de una partida en curso en este build (muebles, cajas, obras, luces, señales, comida, herramientas…), cada uno confirmado modelo válido. Una pulsación y el objeto cae donde miras, en el suelo.
- **Ajusta lo que colocas** — el último objeto se mueve un cuarto de metro por pulsación en los ejes del mundo, gira quince grados, se congela en su sitio (nada lo mueve, ni tú atravesándolo), se borra; **Borrar todo** quita todo lo que el spooner colocó.

Su spooner vuela una cámara libre y arrastra con el ratón; este es a la manera del menú — los objetos son los mismos, hechos por las mismas tareas de creación, mostrados y guardados igual.

### Sandbox

En `Diversión → Sandbox` — los juguetes de física, sobre un mismo núcleo: los peatones y vehículos cercanos se escanean en los pools del juego y se empujan con el impulso nativo del juego (escalado por masa, así que el mismo número mueve a una persona y a un camión).

- **Onda de choque** — una pulsación lanza todo en 15 m lejos de ti.
- **Campo de fuerza** — el mismo empujón, varias veces por segundo, para lo que entre en 6 m.
- **Terremoto** — diez segundos: la cámara sacude, los vehículos saltan y derrapan, la gente se agita.
- **Inversor de gravedad** — lo que te rodea pierde su gravedad y flota hacia arriba; apagar la devuelve.
- **Coches en gravedad reducida** — los vehículos conservan un cuarto de su gravedad como empuje hacia abajo: flotan sobre los baches en vez de salir volando.
- **Lluvia de meteoros** — explosiones en puntos aleatorios a tu alrededor, nunca a menos de doce metros.
- **Explosiones en cadena** — un vehículo destrozado hace explotar los de al lado.
- **Arma fun** — lo que disparas, a elegir: clavado en el sitio (dispara de nuevo para soltar), flotando unos segundos, derribado (la gente se levanta después) — o borrado, sin deshacer.
- **Telequinesis** — lo que miras flota frente a ti y sigue tu apuntado; una línea lo lanza hacia donde miras.
- **Tornado** — un embudo deambula a tu alrededor: lo que alcanza gira, sube y sale despedido.
- **Agujero negro** — un punto delante de ti lo atrae todo; lo que llega al centro desaparece.
- **Dash** — un salto corto hacia donde miras, frenado antes de los muros.
- **Asiento eyectable** — fuera del vehículo y directo hacia arriba.
- **Estela de fuego** — fuegos detrás de ti al moverte.
- **Toque incendiario** — la gente que rozas prende fuego.
- **Money Gun**: cae dinero donde aterrizan tus tiros — los props de botin que pagan al recogerlos. **Golpe al suelo**: en el aire a pie, directo hacia abajo, y todo alrededor del aterrizaje sale despedido, sin dano de caida.
- **Tirachinas**: lo que disparas sale lanzado hacia donde miras. **Teletransporte**: un disparo te lleva a lo que toca, una vez por segundo.
- **Lluvia de coches / peatones**: vehiculos y gente caen del cielo a tu alrededor — treinta guardados cada uno. **Modo zombi**: la mitad de la gente se convierte, solo punos. **Vehicle gun**: cada disparo lanza un vehiculo hacia donde miras. **Stunts**: dash, gran salto y salto lateral — los kicks de Menyoo.

Los juguetes no arrancan solos tras reiniciar (solo se recuerda el modo de arma elegido) — como en los demás menús, los destructivos piden opt-in cada sesión.

### Emotes y Fortnite HUD

En `Fun → Emote Wheel & Fortnite HUD` — una suite completa de emotes portada de [VI-Emotes](https://github.com/skicarver522/VI-Emotes), impulsada por un motor nativo de poses esqueléticas:

- **Emote Wheel** — una rueda radial (pulsa RB + B en mando, Z en teclado): 115 emotes integrados, listos desde el inicio.
- **Emotes Locker** — el navegador: cada emote con su vista previa, favoritos a un clic.
- **Party Mode** — los NPC cercanos bailan en sincronía contigo; radio y cantidad a elegir.
- **Música de emote** — cada emote con su propia pista, intro y bucle.
- **Fortnite HUD** — la barra superpuesta, activable en cualquier momento con F7.
- **Full Emotes Pack** — una descarga opcional en el menú añade el pack comunitario (1.391 emotes) a los integrados.

### Paneles superpuestos

En `Ajustes → Overlay`:

| Panel | Descripción |
|---|---|
| **FPS** | La tasa de imágenes real en el juego, más la tasa de generación de imágenes mientras está activa. |
| **Detalles de CptnTrainer** | Uso de CPU, GPU y RAM, carga 3D y VRAM de la GPU, información de consola y build, estado del upscaler, la generación de imágenes y el ray-tracing, resolución de la ventana y coste de rendimiento del panel. |
| **Velocímetro** | Una barra de velocidad receptiva al conducir. |
| **Logs** | Escribe `CptnTrainer.log` mientras está activado. |
| **Captura de pantalla** | Captura el siguiente fotograma como PNG, sin el menú del trainer. |

El panel de Detalles se ajusta automáticamente a su contenido y siempre se renderiza debajo del menú principal.

El menú del trainer y los paneles superpuestos quedan excluidos de los métodos de captura de pantalla soportados.

### Inyector

Un inyector simple y honesto:

- Un solo archivo: el trainer está integrado en `CptnTrainer-Injector.exe` (unos 110 MB), así que no hay nada más que copiar, mover ni mantener junto.
- Una `CptnTrainer.dll` dejada junto al exe se usa en lugar del trainer integrado (útil para probar una build); el log dice exactamente cuál se cargó, así que una copia obsoleta nunca pasa desapercibida. Bórrala para volver al trainer integrado.
- Selecciona el proceso del juego en ejecución con `↑ / ↓`, pulsa `Enter` para inyectar.
- Solo se listan las ventanas de aplicación visibles; los procesos de sistema y de fondo quedan excluidos.
- Protección contra doble inyección — se niega a inyectar dos veces en el mismo proceso, o en un segundo proceso mientras otro ya ejecuta el trainer.
- Códigos de error precisos (`INJ-01` a `INJ-11`) escritos en el log cuando algo falla.
- Visor de logs integrado: `CptnTrainer-Injector.exe logs`.
- Soporta distintos ports y cargadores del juego, incluidos FoxHound y Darner.
- Desinyección y reinyección sin reiniciar el juego — la secuencia de cierre está endurecida: los hilos de trabajo se unen correctamente, los hooks se restauran, y la DLL prefiere quedarse cargada-pero-inerte antes que descargarse bajo código en ejecución.

---

## Estado

> [!WARNING]
> Este proyecto es un trabajo en progreso. Algunas características son experimentales y pueden cambiar entre builds del juego.

- Las características marcadas **[WIP]** dependen de suposiciones sobre el interior del juego. Pueden no tener efecto o, en casos raros, cerrar el juego.
- Las características que se sabe que causan cierres aparecen atenuadas, pero aún pueden ocurrir problemas inesperados.
- Algunos paneles pueden mostrar `-` cuando el juego no expone la información requerida a un trainer inyectado (por ejemplo, la resolución de escena/salida o los contadores de GPU en vivo).
- Las actualizaciones del juego pueden romper características existentes o requerir correcciones de compatibilidad.
- El backend **Mando DualSens** es recién llegado — si tu mando de PlayStation se queda mudo en ese modo, repórtalo (ver abajo), nada ayuda más que eso.

---

## Créditos

CptnTrainer se apoya en el trabajo de:

- **[SPIN0ZAi](https://github.com/SPIN0ZAi)** — los vehículos Special & Standout, las acciones de arsenal en masa, los controles de invocación y cuidado de vehículos, y toda la suite de emotes: rueda, locker, party mode y Fortnite HUD.
- **[VI-Emotes](https://github.com/skicarver522/VI-Emotes)** — el motor de emotes y el formato de poses del que se porta la suite (MIT).
- **[Kerosene](https://github.com/ACDevkit/Kerosene)** — la investigación del taller de tuning y la creación de objetos de la que se porta el Spooner.
- **[Save Garage](https://github.com/NotHGM/save-garage) y [Astra XO](https://github.com/jazzbuzz/astraxo-gta6-save-editor)** — los datos verificados de presets de vehículos especiales (GPL-3.0).
- **[Palmshift](https://github.com/Piixell/Palmshift)** — las valoraciones de rendimiento de vehículos ajustadas por la comunidad.

## Comentarios

Si algo se cierra, funciona mal o parece incorrecto, [abre un issue](../../issues) describiendo:

- Qué estabas haciendo.
- Qué característica estabas usando.
- Qué esperabas que ocurriera.
- Qué ocurrió en realidad.

### Logs

Incluir tu archivo de log ayuda considerablemente.

Primero, activa el registro en:

`Menú principal → Ajustes → Otros → Logs`

Luego adjunta el siguiente archivo a tu issue:

```text
%LOCALAPPDATA%\victory\CptnTrainer\CptnTrainer.log
```
- Selección e inyección del proceso del juego.
- Desinyección y reinyección del trainer.

Los comentarios y reportes de errores ayudan a mejorar CptnTrainer y su compatibilidad con los builds futuros del juego.
