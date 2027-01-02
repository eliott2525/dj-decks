# J1 · Comment la roue tient et tourne

Ouvre `J1.html` dans un navigateur. Choisis **Le centre**, puis **02 Roue et axe → Isoler**. Tu vois le dessous de la pièce que tu tiendras en main. Fais-la pivoter en glissant le doigt. **Replacer** revient à la coupe avec la même pièce sélectionnée. Reclique sur 02 pour tout voir. **Fixe / mobile** colore en orange les pièces qui tournent et en bleu celles qui restent en place. Dans **Montée**, clique sur **Tourner**. Le point orange est un repère à l’écran.

## Le centre

Le plateau, le bord strié et le cylindre au milieu s’impriment ensemble. Ce cylindre sert d’axe. Il traverse le trou du roulement. Le roulement est vendu en un bloc. Deux rangées de billes permettent à sa bague intérieure de tourner pendant que l’extérieur reste dans le socle.

Au-dessus, une marche sur l’axe appuie sur la bague intérieure. Au-dessous, la rondelle imprimée 05 la retient avec trois vis. Son grand trou laisse passer le bout de l’axe. La petite pastille rouge 06 est un aimant logé **dans l’axe**. La puce verte 08 mesure son orientation, à travers un peu d’air. Le support 09 porte cette carte et ferme le logement de la bague extérieure.

La liste `J1-pieces.csv` compte les pièces que l’on manipule. 04a et 04b désignent deux zones d’un seul roulement 04. Les vis 07 font 12 mm et les vis 10 font 25 mm. Vérifier que l’identifiant du modèle au bas de la vue correspond à la colonne Modèle des deux listes. Chaque bande de cuivre compte une fois. Le fil, le ruban de fixation et la colle apparaissent dans `J1-budget.csv`. Le nombre de fils et les longueurs resteront à fixer avec la carte du lecteur. L’éclaté déplace la carte tactile sur la gauche pour la rendre visible.

## Avant de réunir les pièces

Ouvrir `J1-achats.html` ou **Références et budget** dans la vue 3D. Chaque magasin a sa liste. Les liens ouvrent les fiches des articles. Choisir la colonne pour une roue ou celle pour deux. Un lot est la quantité vendue ensemble. Par exemple, pour les vis 07, un seul lot de dix couvre trois vis par roue et deux de réserve, même pour deux roues.

Le premier achat suppose que l’on dispose déjà d’une imprimante PETG avec un lit utile de 210 × 210 mm et du matériel de mesure. Vérifier la liste de ce que l’on peut emprunter. Chiffrer le reste, les minimums de commande et les livraisons manquantes avant de demander un accord sur l’ensemble.

Vérifier en particulier le délai de la carte 08 et faire confirmer le contenu du kit. Si l’aimant manque, arrêter le calcul du panier et chiffrer séparément une pastille compatible avec le logement et le capteur. Vérifier aussi les connecteurs montés. Le dessin suppose des fils soudés à la carte, sans barrette verticale sur P1. Repérer les deux extrémités de chaque fil. Prévoir une retenue pour que les fils ne tirent pas sur les soudures.

## Premier essai, avant une grande impression

**Seul `TEST-fit.stl` sert au premier essai.** Il contient deux petites formes à imprimer ensemble, puis à séparer. Au milieu, un bout de l’axe 02 avec son logement d’aimant. Autour, le début du logement 03. Aucune des deux ne se monte sur la roue.

1. Vérifier la référence du roulement et la forme des bagues sur la pièce réelle. Utiliser un roulement disponible ou emprunté si possible. Noter si le roulement seul démarre facilement, dans les deux sens, sans point dur. Aucune commande n’est validée.
2. Charger le fichier en millimètres, à 100 %, dans le logiciel de l’imprimante. Conserver l’orientation. Le profil de départ simulé utilise du PETG, une buse de 0,4 mm, des couches de 0,2 mm, quatre parois, cinq couches pleines sur chaque face et 30 % de remplissage. Choisir les températures prescrites pour ce filament et ce lit. Utiliser la même machine et le même profil pour la suite.
3. Une fois les deux formes froides, essayer chacune séparément. L’axe court doit entrer à la main sans basculer dans le trou. L’extérieur du roulement doit entrer droit dans la grande bague imprimée. Vérifier que le plastique ne touche ni les protections métalliques des billes ni l’autre bague. Ne pas forcer. Un point dur, une bague qui glisse ou un basculement visible imposent une correction du diamètre concerné.
4. Essayer aussi le taraud M3 dans un des petits trous de la forme centrale. Le taraud taille le filet de la vis. Vérifier qu’il reste assez de matière et que le plastique ne fend pas. Essayer l’aimant à sec. Mesurer le diamètre de chaque logement et noter le profil. Ne jamais corriger un ajustement en redimensionnant toute la roue.
5. Vérifier que la petite pente au pied de l’axe ne bute pas sur l’entrée de la bague. L’épaulement plat doit porter. Le petit essai laisse encore deux inconnues. L’axe long peut ne pas être droit et la grande surface peut se relever aux bords pendant l’impression. Vérifier ces deux points sur les vraies pièces.

### Vérifier le principe du toucher

Un échec du tactile peut changer toute la roue. Avant d’imprimer le grand plateau, faire un essai à plat avec une chute de PETG de 4 mm, le même double face et le disque en aluminium isolé. Disposer le cuivre comme décrit dans **Socle et cuivre**. Intercaler des cales isolantes de 1,6 mm en dehors du cuivre pour représenter l’air sous le plateau. Reproduire le chemin du fil et la position de la carte. Vérifier d’abord le montage sans courant.

La carte 12 est une Adafruit ADA1982. Elle donne une mesure numérique par le bus I²C. Le logiciel actuel du lecteur attend une réponse oui ou non. Il faut donc un banc de mesure séparé pour cet essai. Ne pas brancher cette carte à la place du capteur du lecteur.

Après validation électrique du banc, enregistrer la valeur filtrée de l’entrée 0, l’heure et le geste. Mesurer quelques secondes de repos avant chaque geste. Garder les mêmes réglages et contrôler que la mesure ne reste pas bloquée à une extrémité de sa plage.

1. Faire 20 contacts légers d’un doigt, moitié au centre, moitié près du bord métallique. Noter aussi le relâchement.
2. Présenter 20 fois la paume à 5 mm, sans contact. Utiliser une cale non conductrice hors de la zone active. Refaire à 2 mm pour repérer les limites.
3. Faire 100 poussées sur le bord plastique seul. Varier le nombre de doigts. Refaire les séries avec puis sans câble audio et avec deux alimentations validées pour le banc.
4. Pour chaque geste, prendre la plus grande baisse de la valeur filtrée par rapport à la médiane au repos. Comparer le plus faible contact à la plus grande baisse parasite, bruit au repos compris. Examiner séparément le survol à 2 mm.

Pour poursuivre, on propose d’exiger un retour au repos après chaque geste et aucune saturation. Le plus faible contact doit valoir au moins deux fois le pire parasite à 5 mm ou au bord. Il faut aussi pouvoir choisir un seuil qui écarte le survol à 2 mm. Si ces conditions échouent, revoir le tactile avant la grande impression. Même un essai concluant resterait à répéter en rotation et avec le lecteur.

## Les cinq impressions qui restent dans la roue

Les fichiers sont orientés pour l’impression. La simulation suppose un lit utile de 210 × 210 mm sans bordure. Vérifier les pinces, la course et la bordure éventuelle sur l’imprimante réelle. Imprimer chaque grande pièce seule. Les masses simulées et les couches figurent dans `J1-pieces.csv`.

- **02** se pose à plat, face du disque contre le lit. L’axe pousse vers le haut. Contrôler le dessous du plateau là où le feutre passe, à 79 mm du centre. Une bosse ferait varier le frein à chaque tour.
- **03** se pose sur la face qui recevra le cuivre. Enlever les fils de plastique des logements. Vérifier les quatre logements hexagonaux, les passages de collier dans les pieds et la portée circulaire du roulement.
- **05** se pose avec ses trois grands logements de tête de vis vers le haut.
- **09** se pose à plat sur le fond. Vérifier le passage des trois têtes de vis, les deux fenêtres latérales, les quatre petits pions et la sortie des fils. Les petits ressauts derrière les têtes et les écrous aident l’imprimante à franchir le vide. Vérifier qu’aucun fil ne gêne l’appui.
- **14** se pose sur sa face pleine. Le logement du ressort regarde vers le haut pendant l’impression. Vérifier que le poussoir coulisse librement dans le guide.

## Montage à blanc, sans alimentation

Suivre l’ordre illustré dans **Dans quel ordre monter la roue ?** Garder les fixations accessibles par le dessous. Monter le dessous avant de brider les pieds. Le bord dépasse largement les pieds. Une pression sur le bord pourrait faire basculer le socle libre. Ce banc ne définit pas la fixation au boîtier final.

**Vis courtes.** Tarauder uniquement les trois avant-trous de l’axe au pas M3 × 0,5. Vérifier une profondeur filetée utile de 9,3 mm pour 07. Les trous sont borgnes. Un taraud de finition peut être nécessaire. Vérifier que les têtes restent en retrait. Les trois trous du socle laissent passer les vis 10 sans filetage.

**Aimant.** Centrer la pastille de 6 × 2,5 mm dans le petit trou de l’axe. Vérifier le sens d’aimantation diamétral, avec les deux pôles côte à côte sur la face présentée à la puce. Le modèle prévoit 0,1 mm de colle au fond. Vérifier la compatibilité de l’époxy avec le plastique et le revêtement sur la pièce d’essai avant collage. Vérifier la retenue après durcissement. Aucun lancer rapide avant confirmation.

**Socle et cuivre.** Insérer les trois écrous 19 côté dessus du socle. Vérifier qu’ils ne dépassent pas. Les maintenir temporairement dans leur logement pendant le retournement. Coller les deux bandes verticales 25 × 75 mm à 47,5 mm à gauche et à droite du centre. Les deux bandes horizontales se placent à la même distance devant et derrière. Mesurer l’épaisseur du cuivre avec la colle, prévue à 0,08 mm par couche. Les quatre coins doivent se toucher électriquement. Vérifier au multimètre. Faire descendre le fil par le petit trou sous la bande avant, à 24 mm à droite du milieu. Garder la jonction sous le plan du cuivre. Éviter tout relief sur la piste. La carte 12 se place sous le socle, près de cette sortie, composants dégagés. La liaison prévue va à son électrode 0. Contrôler que la fixation laisse les composants et les contacts libres.

**Frein ouvert.** Découper dans la bande un rond de feutre de 10 mm de diamètre. Contrôler une épaisseur de 2 mm, colle comprise, et la tenue sur le poussoir 14. Insérer l’écrou 15 dans son logement par le haut. Enfiler le contre-écrou 16 sur la vis 17 puis engager la vis par dessous dans 15. Poser 18 sur l’extrémité de 17. Glisser 14 par dessus, son creux autour du ressort et son feutre vers la roue. Vérifier que l’extrémité de la vis soutient le ressort sans le décentrer. Commencer sans appui du feutre. La vue **Frein** montre le réglage de travail proposé.

**Retournement.** Poser provisoirement trois languettes souples isolantes de 1,6 mm près du bord du socle, en dehors du cuivre et du frein. Laisser une extrémité de chaque languette descendre entre le socle et le bord strié, accessible du dessous. Vérifier à blanc que chaque languette se retire librement. Descendre la roue 02 sur les cales, axe dans le trou. Garder les deux pièces ensemble en les retournant. Poser le dessus à plat sur une surface propre, axe vers le haut. Les écrous et le poussoir restent ainsi entre la roue et le socle.

**Roulement.** Glisser 04 sur l’axe et dans le socle sans effort sur les billes. Les appuis proposés font 31,5 mm de diamètre sur la bague intérieure et 46 mm d’ouverture sur l’extérieure. Vérifier ces cotes et le chanfrein sur le roulement reçu. Le chanfrein est la pente à l’entrée du trou. Poser 05 sur la bague intérieure. Serrer progressivement les trois vis courtes 07 à la main. Aucun frottement contre les protections des billes n’est admis.

**Lecture.** Poser 08 dans 09, puce vers l’aimant. Présenter à sec les quatre trous sur les pions de 2,4 mm. Ils entourent la puce sur un rectangle de 18 × 11 mm. Le centre de la carte est décalé de 6,5 mm. Faire passer les fils sous la carte par la fente. Le dessin suppose un circuit de 1,6 mm et une puce qui dépasse de 1,1 mm. Mesurer ces hauteurs, les soudures et le dégagement des fils. Fixer la carte au double face uniquement sur les surfaces libres.

**Fermeture.** Engager la collerette de 09 dans 03. Visser progressivement les trois vis longues 10 dans les écrous 19. Le fond 09 porte sur la bague extérieure. Un interstice de 0,25 mm est prévu entre les deux plastiques lorsque la bague mesure exactement 20,6 mm. Ne pas chercher à le fermer par serrage. Contrôler qu’il reste un interstice régulier et que la bague ne claque pas. Retourner l’ensemble et retirer les trois cales avant de tourner. Reprendre le montage si le plastique fléchit, si une vis se desserre ou si un point dur apparaît.

**Contrôle par les deux fenêtres.** À l’arrêt, regarder l’entrefer de côté à travers chaque fenêtre de 09. C’est l’espace entre la puce et l’aimant. Introduire une cale plastique étroite de hauteur connue, sans forcer. Retirer la cale avant chaque mouvement. Viser 1,5 mm. Pour le centrage, photographier les deux profils avec une échelle dans le même plan. Comparer le milieu de l’aimant à celui du boîtier de la puce sur les deux axes. Mesurer sur un tour par petits pas, puis après démontage et remontage. Vérifier aussi le centre actif indiqué sur la fiche du boîtier.

Viser un écart radial maximal de 0,25 mm. Les jeux peuvent totaliser 0,38 mm, avant même les défauts de fabrication. Si la précision de la mesure est insuffisante ou si l’écart est trop grand, revoir le guidage avant tout essai électrique.

**Banc.** Placer deux tasseaux de 300 × 25 × 25 mm à plat, parallèles à la ligne du centre vers le frein. Chaque tasseau reçoit deux pieds. Centrer les pieds sur le bois, comme dans la coupe de la notice 3D. Glisser un collier de serrage souple de 4,8 × 1,5 mm au maximum dans les deux ouvertures de chaque pied, puis sous le tasseau. Mettre la fermeture sur le côté. Serrer sans écraser le plastique. Garder les fils libres au milieu.

Brider les quatre extrémités à un établi ouvert au milieu. Laisser de la place sous le frein pour deux clés. À l’arrêt, tester un appui progressif sur les quatre côtés du plateau. Si un pied glisse, se soulève ou se fend, arrêter. Ce maintien provisoire sert aux essais lents. Sa résistance aux gestes de scratch reste à vérifier.

**Dessus.** Tester le double face sur une chute du même PETG et sur l’aluminium. Vérifier son épaisseur de 0,2 mm et sa tenue sous un effort parallèle à la surface. Poser les bandes de 10 mm sur des surfaces planes et propres, en une seule couche. Répartir les bandes symétriquement sous le disque, sans chevauchement ni débord. Avant collage, centrer le disque en mesurant la même largeur de plastique à trois endroits espacés de 120°, entre les stries. Viser 20 mm. Repérer le contour sur des languettes de ruban amovible. Coller, retirer les languettes et vérifier que le métal reste isolé. Faire tourner doucement en observant l’écart entre le plateau et le cuivre, à vide puis sous une main. Aucun frottement n’est admis. Toute fixation qui glisse ou se décolle arrête l’essai.

**Frein.** Le réglage se fait à l’atelier, par dessous, roue arrêtée. Avec une clé de 10, tourner 17 par huitièmes de tour jusqu’au premier contact. Le point de départ du dessin correspond à cet instant. Repérer cette position sur la tête de vis. Le pas est de 1 mm par tour. Essayer par quarts de tour en comparant la résistance dans les deux sens. La simulation couvre 0 à 4 tours après contact avec une position indicative à 2,5 tours. S’arrêter au premier accrochage. Une fois le réglage choisi, maintenir la vis et bloquer le contre-écrou 16 avec une deuxième clé de 10. Vérifier qu’un petit mouvement reste possible dans les deux sens sans à-coup. Si le départ accroche même frein reculé, vérifier le roulement et le montage avant d’appuyer davantage.

## Ce qui peut invalider la proposition

Le contrôle numérique porte sur des cotes idéales. Il ne prouve ni le maintien des vis après usage ni la résistance à la déformation. Le disque ne doit pas se soulever, l’axe ne doit pas tourner dans la bague et le feutre ne doit pas se décoller.

Le cuivre fixe doit détecter la main à travers l’air et le plastique. Le survol, la flexion du plateau et le branchement audio peuvent modifier le signal. Il faut d’abord contrôler l’électronique avec le lecteur, sa protection, les fils, la tension et les défauts de capteur. Le fichier 3D ne donne aucune autorisation de mise sous tension.

Pour la carte 08, vérifier la révision, le schéma et la sérigraphie de P1. En mode 3,3 V, contrôler sur le schéma du kit la liaison entre VDD et 3V3. Le marquage 5V de VDD peut prêter à confusion. Ne pas déduire le câblage du seul numéro des broches.

Sur un banc validé, relever l’angle, le diagnostic AS5048A (0x3FFD) et l’amplitude (0x3FFE) sur un tour entier. Essayer des écarts de 1,0, 1,5 et 2,0 mm sur le banc. Exiger une compensation terminée, sans débordement COF ni alerte de champ faible ou fort. Un défaut peut figer l’angle. Vérifier qu’un défaut de champ entraîne bien le relâchement de la main côté lecteur avant tout essai de scratch.

Ensuite, vérifier les poussées du bord sans arrêt intempestif, le toucher léger au milieu et en périphérie, le relâchement et le retour en arrière. Refaire le test avec la main proche sans contact. Si la main est parfois manquée ou si le bord déclenche le scratch, le tactile reste à revoir. La comparaison avec une CDJ-3000 se fait en dernier.
