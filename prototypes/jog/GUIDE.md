# J1 · Comment la roue tient et tourne

Ouvre `J1.html` dans un navigateur. Choisis **Le centre**, puis **02 Roue et axe → Isoler**. Tu vois le dessous de la pièce que tu tiendras en main. Fais-la pivoter en glissant le doigt. **Replacer** remet les autres pièces autour. **Montée → Fixe / mobile → Tourner** montre ce qui bouge. Le point orange est un repère à l’écran.

## Le centre

Le plateau, le bord strié et le cylindre au milieu s’impriment ensemble. Ce cylindre sert d’axe. Il traverse le trou du roulement. Le roulement est vendu en un bloc. Deux rangées de billes permettent à sa bague intérieure de tourner pendant que l’extérieur reste dans le socle.

Au-dessus, une marche sur l’axe appuie sur la bague intérieure. Au-dessous, la rondelle imprimée 05 la retient avec trois vis. Son grand trou laisse passer le bout de l’axe. La petite pastille rouge 06 est un aimant logé **dans l’axe**. La puce verte 08 mesure son orientation, à travers un peu d’air. Le support 09 porte cette carte et ferme le logement de la bague extérieure.

La liste `J1-pieces.csv` compte les pièces que l’on manipule. 04 et 04b arrivent ensemble. Les deux groupes de trois vis sont identiques. Chaque bande de cuivre compte une fois. Le fil, le ruban de fixation et la colle apparaissent dans `J1-budget.csv`. Le nombre de fils et les longueurs resteront à fixer avec la carte du lecteur. L’éclaté déplace la carte tactile sur la gauche pour la rendre visible.

## Avant de réunir les pièces

Ouvrir **Références et budget** dans la vue 3D. Le premier achat suppose que l’on dispose déjà d’une imprimante PETG avec un lit utile de 210 × 210 mm et du matériel de mesure. Vérifier la liste de ce que l’on peut emprunter. Chiffrer le reste, les minimums de commande et les livraisons manquantes avant de demander un accord sur l’ensemble.

Vérifier en particulier le délai de la carte 08 et faire confirmer le contenu du kit. Si l’aimant manque, arrêter le calcul du panier et chiffrer séparément une pastille compatible avec le logement et le capteur. Vérifier aussi les connecteurs montés. Le dessin suppose des fils soudés à la carte, sans barrette verticale sur P1. Repérer les deux extrémités de chaque fil. Prévoir une retenue pour que les fils ne tirent pas sur les soudures.

## Premier essai, avant une grande impression

**Seul `TEST-fit.stl` sert au premier essai.** Il contient deux petites formes à imprimer ensemble, puis à séparer. Au milieu, un bout de l’axe 02 avec son logement d’aimant. Autour, le début du logement 03. Aucune des deux ne se monte sur la roue.

1. Vérifier la référence du roulement et la forme des bagues sur la pièce réelle. Utiliser un roulement disponible ou emprunté si possible. Aucune commande n’est validée.
2. Charger le fichier en millimètres, à 100 %, dans le logiciel de l’imprimante. Conserver l’orientation. Le profil de départ simulé utilise du PETG, une buse de 0,4 mm, des couches de 0,2 mm, quatre parois, cinq couches pleines sur chaque face et 30 % de remplissage. Choisir les températures prescrites pour ce filament et ce lit. Utiliser la même machine et le même profil pour la suite.
3. Une fois les deux formes froides, essayer chacune séparément. L’axe court doit entrer à la main sans basculer dans le trou. L’extérieur du roulement doit entrer droit dans la grande bague imprimée. Vérifier que le plastique ne touche ni les protections métalliques des billes ni l’autre bague. Ne pas forcer. Un point dur, une bague qui glisse ou un basculement visible imposent une correction du diamètre concerné.
4. Essayer aussi le taraud M3 dans un des petits trous de la forme centrale. Le taraud taille le filet de la vis. Vérifier qu’il reste assez de matière et que le plastique ne fend pas. Essayer l’aimant à sec. Mesurer le diamètre de chaque logement et noter le profil. Ne jamais corriger un ajustement en redimensionnant toute la roue.
5. Le petit essai laisse encore deux inconnues. L’axe long peut ne pas être droit et la grande surface peut se relever aux bords pendant l’impression. Vérifier ces deux points sur les vraies pièces.

### Vérifier le principe du toucher

Un échec du tactile peut changer toute la roue. Avant d’imprimer le grand plateau, faire un essai à plat avec une chute de PETG de 4 mm, le même double face et le disque en aluminium isolé. Disposer le cuivre comme décrit dans **Main**. Intercaler des cales isolantes de 1,6 mm en dehors du cuivre pour représenter l’air sous le plateau. Reproduire le chemin du fil et la position de la carte. Vérifier d’abord le montage sans courant.

Uniquement après validation électrique séparée, comparer le survol, un contact léger au centre, un contact près du bord en métal et une poussée du plastique seul. Refaire en variant l’écart sous le plateau. Noter pour chaque geste si la sortie change et si elle revient au repos. Si les gestes se confondent, revoir le tactile avant la grande impression. Même un essai concluant resterait à répéter en rotation.

## Les cinq impressions qui restent dans la roue

Les fichiers sont orientés pour l’impression. La simulation suppose un lit utile de 210 × 210 mm sans bordure. Vérifier les pinces, la course et la bordure éventuelle sur l’imprimante réelle. Imprimer chaque grande pièce seule. Les masses simulées et les couches figurent dans `J1-pieces.csv`.

- **02** se pose à plat, face du disque contre le lit. L’axe pousse vers le haut. Contrôler le dessous du plateau là où le feutre passe, à 79 mm du centre. Une bosse ferait varier le frein à chaque tour.
- **03** se pose sur la face qui recevra le cuivre. Enlever les fils de plastique des logements. Vérifier l’ouverture hexagonale du frein et la portée circulaire du roulement.
- **05** se pose avec ses trois grands logements de tête de vis vers le haut.
- **09** se pose à plat sur le fond. Vérifier le passage des trois têtes de vis et la sortie des fils.
- **14** est un petit cylindre plein en apparence. Vérifier qu’il coulisse librement dans le guide.

## Montage à blanc, sans alimentation

Suivre l’ordre illustré dans **Dans quel ordre monter la roue ?** Garder les fixations accessibles par le dessous. Monter le dessous avant de brider les pieds. Le bord dépasse largement les pieds. Une pression sur le bord pourrait faire basculer le socle libre. Ce banc ne définit pas la fixation au boîtier final.

**Support.** Essayer le roulement sans l’axe. Les surfaces de contact proposées font 31,5 mm de diamètre sur la bague intérieure et 46 mm d’ouverture sur l’extérieure. Les vérifier sur le modèle ISB livré. Le socle et le fond 09 doivent retenir la bague extérieure sans la déformer. Soutenir provisoirement le roulement par dessous pendant la pose de la roue. Ne transmettre aucun effort d’emmanchement par les billes.

**Vis.** Tarauder les trois avant-trous de l’axe et les trois du socle au pas M3 × 0,5. Vérifier une profondeur filetée utile de 9,3 mm pour 07 et 8 mm pour 10. Les trous sont borgnes. Un taraud de finition peut être nécessaire. Vérifier que les têtes restent en retrait. Serrer progressivement à la main. Refaire le contrôle de rotation après chaque groupe de vis. Si la roue frotte ou si un filet se déforme, arrêter.

**Aimant.** Centrer la pastille de 6 × 2,5 mm dans le petit trou de l’axe. Vérifier le sens d’aimantation diamétral, avec les deux pôles côte à côte sur la face présentée à la puce. Le modèle prévoit 0,1 mm de colle au fond. Vérifier la compatibilité de l’époxy avec le plastique et le revêtement sur la pièce d’essai avant collage. Vérifier la retenue après durcissement. Aucun lancer rapide avant confirmation.

**Lecture.** Présenter la carte 08, puce vers le haut. Les quatre trous de la carte entourent la puce. Le centre du rectangle de la carte est décalé d’environ 6,5 mm. Utiliser le centre des trous, vérifier la carte reçue puis ajuster sa position avant de la fixer. Faire passer les fils sous la carte par la fenêtre de 09. Le dessin suppose un circuit de 1,6 mm et une puce qui dépasse de 1,1 mm. Mesurer ces hauteurs, les soudures et le dégagement des fils.

Viser 1,5 mm d’air entre le dessus de la puce et l’aimant. Viser au plus 0,25 mm de décentrage sur tout le tour. Les jeux des pièces peuvent déjà totaliser 0,40 mm avant correction. Mesurer le déplacement du centre de la pastille par rapport à la puce sur un tour entier, puis après un démontage. Si l’alignement ne tient pas, revoir le guidage avant tout essai électrique.

**Main.** Coller d’abord deux bandes verticales 25 × 75 mm à 47,5 mm à gauche et à droite du centre. Les deux bandes horizontales se placent à la même distance devant et derrière. Les quatre coins doivent se toucher électriquement. Vérifier au multimètre. Faire descendre le fil par le petit trou sous la bande avant, à 24 mm à droite du milieu. Garder la jonction sous le plan du cuivre. Éviter tout relief sur la piste. La carte 12 se place sous le socle, près de cette sortie, composants dégagés. La liaison prévue va à son entrée PAD.

**Banc.** Placer deux tasseaux de 300 × 25 × 25 mm à plat, parallèles à la ligne du centre vers le frein. Chaque tasseau reçoit deux pieds. Centrer les pieds sur le bois, comme dans la coupe de la notice 3D. Glisser un collier de serrage souple de 4,8 × 1,5 mm au maximum dans les deux ouvertures de chaque pied, puis sous le tasseau. Mettre la fermeture sur le côté. Serrer sans écraser le plastique. Garder les fils libres au milieu.

Brider les quatre extrémités à un établi ouvert au milieu. Laisser de la place sous le frein pour deux clés. À l’arrêt, tester un appui progressif sur les quatre côtés du plateau. Si un pied glisse, se soulève ou se fend, arrêter. Ce maintien provisoire sert aux essais lents. Sa résistance aux gestes de scratch reste à vérifier.

**Dessus.** Utiliser le double face de 0,2 mm sur des surfaces planes et propres. Répartir les bandes symétriquement sous le disque, sans chevauchement ni débord. Centrer le disque, contrôler le bord, vérifier que le métal reste isolé. Faire tourner doucement en observant l’écart entre le plateau et le cuivre, à vide puis sous une main. Aucun frottement n’est admis. Toute fixation qui glisse ou se décolle arrête l’essai.

**Frein.** Le réglage se fait à l’atelier, par dessous, roue arrêtée. Avec une clé de 10, tourner 17 par huitièmes de tour jusqu’au premier contact. Le point de départ du dessin correspond à cet instant. Une fois le réglage choisi, maintenir la vis et bloquer le contre-écrou 16 avec une deuxième clé de 10. Vérifier qu’un petit mouvement reste possible dans les deux sens sans à-coup. Si le départ accroche même frein reculé, vérifier le roulement et le montage avant d’appuyer davantage.

## Ce qui peut invalider la proposition

Le contrôle numérique porte sur des cotes idéales. Il ne prouve ni le maintien des vis après usage ni la résistance à la déformation. Le disque ne doit pas se soulever, l’axe ne doit pas tourner dans la bague et le feutre ne doit pas se décoller.

Le cuivre fixe doit détecter la main à travers l’air et le plastique. Le survol, la flexion du plateau et le branchement audio peuvent modifier le signal. Il faut d’abord contrôler l’électronique avec le lecteur, sa protection, les fils, la tension et les défauts de capteur. Le fichier 3D ne donne aucune autorisation de mise sous tension.

Ensuite, vérifier les poussées du bord sans arrêt intempestif, le toucher léger au milieu et en périphérie, le relâchement et le retour en arrière. Refaire le test avec la main proche sans contact. Si la main est parfois manquée ou si le bord déclenche le scratch, le tactile reste à revoir. La comparaison avec une CDJ-3000 se fait en dernier.
